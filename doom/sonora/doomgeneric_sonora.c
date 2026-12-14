//
// Copyright(C) 2026 The Sonora contributors
//
// This file is part of Sonora Pocket's port of doomgeneric
// (by ozkl), which is derived from Chocolate Doom (Simon Howard) and Doom
// (id Software). This file covers only its platform layer; the game and its
// engine are their work.
//
// This program is free software; you can redistribute it and/or
// modify it under the terms of the GNU General Public License
// as published by the Free Software Foundation; either version 2
// of the License, or (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU General Public License for more details.
//
// DESCRIPTION:
//	doomgeneric's platform layer for Sonora Pocket. Sonora starts this program
//	and shows what it draws: each frame goes into a shared file that
//	Sonora reads, and keys come in on standard input. Nothing else passes
//	between the two programs.
//
//	    sonora-doom -iwad DOOM1.WAD -frame FILE [-dir SAVES]
//
//	The frame file (made here, at FRAME_BYTES):
//	    0   "SDF1"
//	    4   frames drawn, counted after the pixels are written
//	    8   what the game shows (STATE_* below)
//	    12  0
//	    16  the name a saved game is being given, NUL-terminated
//	    64  320 x 200 pixels, 0x00RRGGBB each, row by row
//
//	Standard input: four bytes a message.
//	    1 down key 0      a key, as doomkeys.h numbers it, down (1) or up
//	    2 lo hi 0         turn: a signed sixteen-bit sideways mouse move
//	    3 on 0 0          hold: the game stops ticking while on
//	    4 0 0 0           the save name is emptied
//	    5 ch 0 0          a character is added to the save name
//	The program ends when the game is quit or standard input closes.
//

#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <time.h>
#include <unistd.h>

#include "doomgeneric.h"
#include "doomkeys.h"
#include "doomstat.h"
#include "d_event.h"
#include "m_argv.h"
#include "m_config.h"
#include "m_controls.h"
#include "m_menu.h"
#include "i_system.h"
#include "s_sound.h"

#define HEADER_BYTES 64
#define FRAME_BYTES (HEADER_BYTES + DOOMGENERIC_RESX * DOOMGENERIC_RESY * 4)

#define STATE_MENU 1
#define STATE_ASKING 2
#define STATE_LEVEL 4
#define STATE_SLIDER 8
#define STATE_NAMING 16

#define KEYQUEUE_SIZE 64

static unsigned short key_queue[KEYQUEUE_SIZE];
static unsigned int key_write = 0;
static unsigned int key_read = 0;

static volatile uint32_t *header;
static uint32_t *pixels;
static uint32_t frames;

// The menu on the screen and the row its cursor is on, as m_menu.c keeps
// them. Both structures are declared there and not in its header.
typedef struct
{
    short status;
    char name[10];
    void (*routine)(int choice);
    char alphaKey;
} sonora_menuitem_t;

typedef struct sonora_menu_s
{
    short numitems;
    struct sonora_menu_s *prevMenu;
    sonora_menuitem_t *menuitems;
    void (*routine)();
    short x;
    short y;
    short lastOn;
} sonora_menu_t;

extern sonora_menu_t *currentMenu;
extern short itemOn;
extern int messageToPrint;
extern boolean messageNeedsInput;

// A saved game being named, as m_menu.c keeps it.
#define SONORA_SAVESTRINGSIZE 24

extern int saveStringEnter;
extern int saveSlot;
extern int saveCharIndex;
extern char savegamestrings[10][SONORA_SAVESTRINGSIZE];
int M_StringWidth(char *string);

static int held;
static uint64_t held_since, held_for;

static uint64_t now_ms(void)
{
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (uint64_t) ts.tv_sec * 1000 + (uint64_t) ts.tv_nsec / 1000000;
}

static int game_state(void)
{
    int state = 0;

    if (menuactive) state |= STATE_MENU;
    if (messageToPrint && messageNeedsInput) state |= STATE_ASKING;
    if (gamestate == GS_LEVEL && !demoplayback) state |= STATE_LEVEL;
    if (menuactive && !messageToPrint && currentMenu != NULL
        && itemOn >= 0 && itemOn < currentMenu->numitems
        && currentMenu->menuitems[itemOn].status == 2) state |= STATE_SLIDER;
    if (menuactive && saveStringEnter) state |= STATE_NAMING;
    return state;
}

static void push_key(int pressed, int key)
{
    key_queue[key_write] = (unsigned short) (((pressed ? 1 : 0) << 8) | (key & 0xff));
    key_write = (key_write + 1) % KEYQUEUE_SIZE;
}

static void turn(int dx)
{
    event_t ev;

    ev.type = ev_mouse;
    ev.data1 = 0;
    ev.data2 = dx;
    ev.data3 = 0;
    D_PostEvent(&ev);
}

static void hold(int on)
{
    if (on && !held) { held = 1; held_since = now_ms(); }
    else if (!on && held) { held = 0; held_for += now_ms() - held_since; }
}

static void name_clear(void)
{
    if (!saveStringEnter || saveSlot < 0 || saveSlot > 9) return;
    saveCharIndex = 0;
    savegamestrings[saveSlot][0] = 0;
}

// A character for the save name, held to what the game's own typing
// allows: the letters its font has, and no more than fit in the box.
static void name_add(int ch)
{
    if (!saveStringEnter || saveSlot < 0 || saveSlot > 9) return;
    if (ch >= 'a' && ch <= 'z') ch -= 'a' - 'A';
    if (ch != ' ' && (ch < '!' || ch > '_')) return;
    if (saveCharIndex >= SONORA_SAVESTRINGSIZE - 1) return;
    if (M_StringWidth(savegamestrings[saveSlot]) >= (SONORA_SAVESTRINGSIZE - 2) * 8) return;
    savegamestrings[saveSlot][saveCharIndex++] = (char) ch;
    savegamestrings[saveSlot][saveCharIndex] = 0;
}

// Everything waiting on standard input, without waiting for more.
static void read_messages(void)
{
    static unsigned char partial[4];
    static int have;
    unsigned char buffer[256];

    for (;;)
    {
        ssize_t n = read(0, buffer, sizeof(buffer));
        if (n == 0) exit(0);
        if (n < 0) return;
        for (ssize_t i = 0; i < n; i++)
        {
            partial[have++] = buffer[i];
            if (have < 4) continue;
            have = 0;
            switch (partial[0])
            {
                case 1: push_key(partial[1], partial[2]); break;
                case 2: turn((int16_t) (partial[1] | (partial[2] << 8))); break;
                case 3: hold(partial[1]); break;
                case 4: name_clear(); break;
                case 5: name_add(partial[1]); break;
            }
        }
    }
}

static void tell_state(void)
{
    int state = game_state();
    char *name = (char *) header + 16;

    header[2] = (uint32_t) state;
    if ((state & STATE_NAMING) && saveSlot >= 0 && saveSlot <= 9)
    {
        strncpy(name, savegamestrings[saveSlot], HEADER_BYTES - 17);
        name[HEADER_BYTES - 17] = 0;
    }
    else
    {
        name[0] = 0;
    }
}

// Quitting: the engine's own I_Quit (set aside in the Makefile) runs its
// exit functions and returns. Here the settings are saved and the program
// ends, which tells Sonora.
void I_Quit(void)
{
    S_Shutdown();
    M_SaveDefaults();
    exit(0);
}

void DG_Init(void)
{
    const char *path = NULL;
    int at = M_CheckParmWithArgs("-frame", 1);
    int fd;
    void *map;

    if (at > 0) path = myargv[at + 1];
    if (path == NULL)
    {
        fprintf(stderr, "sonora-doom: no -frame file\n");
        exit(2);
    }
    fd = open(path, O_RDWR | O_CREAT, 0600);
    if (fd < 0 || ftruncate(fd, FRAME_BYTES) != 0)
    {
        fprintf(stderr, "sonora-doom: %s: %s\n", path, strerror(errno));
        exit(2);
    }
    map = mmap(NULL, FRAME_BYTES, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
    close(fd);
    if (map == MAP_FAILED)
    {
        fprintf(stderr, "sonora-doom: mmap: %s\n", strerror(errno));
        exit(2);
    }
    header = map;
    pixels = (uint32_t *) ((char *) map + HEADER_BYTES);
    memcpy((void *) header, "SDF1", 4);
    header[1] = 0;
    header[2] = 0;
    header[3] = 0;
    fcntl(0, F_SETFL, fcntl(0, F_GETFL) | O_NONBLOCK);
}

void DG_DrawFrame(void)
{
    read_messages();
    memcpy(pixels, DG_ScreenBuffer, DOOMGENERIC_RESX * DOOMGENERIC_RESY * 4);
    tell_state();
    __sync_synchronize();
    header[1] = ++frames;
}

void DG_SleepMs(uint32_t ms)
{
    usleep(ms * 1000);
}

uint32_t DG_GetTicksMs(void)
{
    return (uint32_t) ((held ? held_since : now_ms()) - held_for);
}

int DG_GetKey(int *pressed, unsigned char *key)
{
    unsigned short data;

    read_messages();
    if (key_read == key_write)
    {
        return 0;
    }
    data = key_queue[key_read];
    key_read = (key_read + 1) % KEYQUEUE_SIZE;
    *pressed = data >> 8;
    *key = data & 0xff;
    return 1;
}

void DG_SetWindowTitle(const char *title)
{
    (void) title;
}

int main(int argc, char **argv)
{
    // Saved games and the settings are written in the folder given.
    for (int i = 1; i + 1 < argc; i++)
    {
        if (strcmp(argv[i], "-dir") == 0 && chdir(argv[i + 1]) != 0)
        {
            fprintf(stderr, "sonora-doom: %s: %s\n", argv[i + 1], strerror(errno));
            return 2;
        }
    }

    doomgeneric_Create(argc, argv);

    // The keys for the next weapon and the one before; the engine leaves
    // both unbound.
    key_nextweapon = ']';
    key_prevweapon = '[';

    for (;;)
    {
        if (held)
        {
            struct pollfd in = { 0, POLLIN, 0 };
            poll(&in, 1, 50);
            read_messages();
            continue;
        }
        doomgeneric_Tick();
    }

    return 0;
}
