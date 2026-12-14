//
// Copyright(C) 2026 The Sonora contributors
//
// This file is part of Sonora Pocket's port of doomgeneric
// (by ozkl), which is derived from Chocolate Doom (Simon Howard) and Doom
// (id Software). This file covers only its sound and music output; the
// game and its engine are their work.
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
//	Sound and music for Sonora Pocket. Everything is mixed here, sixteen-bit
//	stereo at 44,100 frames a second, and written to standard output for
//	Sonora to play: the sound effects as the WAD holds them, and the
//	music's scores played on a small synthesizer of plain waveforms (no
//	instrument samples). The samples follow the clock, not the game's
//	frames; what Sonora has not taken in time is dropped.
//

#include <errno.h>
#include <fcntl.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

#include "doomtype.h"
#include "i_sound.h"
#include "m_misc.h"
#include "w_wad.h"
#include "z_zone.h"

#define RATE 44100
#define CHANNELS 16
// The most written at once: a tenth of a second.
#define MOST (RATE / 10)

// Two settings of the engine's own sound code that its configuration file
// still names; neither applies here.
int use_libsamplerate = 0;
float libsamplerate_scale = 0.65f;

static boolean sfx_prefix;
static uint64_t written_until;
static int writing;

static uint64_t now_frames(void)
{
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (uint64_t) ts.tv_sec * RATE + (uint64_t) ts.tv_nsec * RATE / 1000000000ull;
}

// ---- sound effects ----

typedef struct
{
    const uint8_t *data;
    uint32_t length;
    uint32_t step;      // 16.16 source samples a frame
    uint32_t at;        // 16.16
    int left, right;    // 0..256
    int lump;
} voice_t;

static voice_t voices[CHANNELS];

static void pan(voice_t *v, int vol, int sep)
{
    // sep 0 is all left, 254 all right; vol 0..127.
    if (sep < 0) sep = 0;
    if (sep > 254) sep = 254;
    v->left = (254 - sep) * vol * 2 / 254;
    v->right = sep * vol * 2 / 254;
}

static boolean SONORA_InitSound(boolean use_sfx_prefix)
{
    sfx_prefix = use_sfx_prefix;
    // A pipe that is full drops samples rather than stopping the game.
    fcntl(1, F_SETFL, fcntl(1, F_GETFL) | O_NONBLOCK);
    written_until = now_frames();
    writing = 1;
    return true;
}

static void SONORA_ShutdownSound(void)
{
    writing = 0;
}

static int SONORA_GetSfxLumpNum(sfxinfo_t *sfx)
{
    char name[9];

    if (sfx->link != NULL)
    {
        sfx = sfx->link;
    }
    if (sfx_prefix)
    {
        M_snprintf(name, sizeof(name), "ds%s", sfx->name);
    }
    else
    {
        M_StringCopy(name, sfx->name, sizeof(name));
    }
    return W_GetNumForName(name);
}

static void SONORA_UpdateSoundParams(int channel, int vol, int sep)
{
    if (channel < 0 || channel >= CHANNELS) return;
    pan(&voices[channel], vol, sep);
}

static int SONORA_StartSound(sfxinfo_t *sfx, int channel, int vol, int sep)
{
    int lump = sfx->lumpnum;
    const uint8_t *data;
    int length;
    unsigned rate;
    uint32_t samples;
    voice_t *v;

    if (channel < 0 || channel >= CHANNELS) return -1;
    data = W_CacheLumpNum(lump, PU_STATIC);
    length = W_LumpLength(lump);
    // Format 3: its rate at byte 2, its length at byte 4, then one
    // unsigned byte a sample, with sixteen bytes of padding at each end.
    if (length < 8 || data[0] != 3 || data[1] != 0) return -1;
    rate = data[2] | (data[3] << 8);
    samples = data[4] | (data[5] << 8) | (data[6] << 16) | ((uint32_t) data[7] << 24);
    if (samples > (uint32_t) length - 8) samples = length - 8;
    if (samples <= 32 || rate == 0) return -1;
    v = &voices[channel];
    v->data = data + 8 + 16;
    v->length = samples - 32;
    v->step = (uint32_t) (((uint64_t) rate << 16) / RATE);
    v->at = 0;
    v->lump = lump;
    pan(v, vol, sep);
    return channel;
}

static void SONORA_StopSound(int channel)
{
    if (channel < 0 || channel >= CHANNELS) return;
    voices[channel].data = NULL;
}

static boolean SONORA_SoundIsPlaying(int channel)
{
    if (channel < 0 || channel >= CHANNELS) return false;
    return voices[channel].data != NULL;
}

static void SONORA_CacheSounds(sfxinfo_t *sounds, int num_sounds)
{
    (void) sounds;
    (void) num_sounds;
}

// ---- music ----

// A song is its score as the WAD holds it (MUS). The score is played at
// 140 ticks a second on up to POLY voices of plain waveforms, each family
// of instruments its own wave and envelope; channel 15 is the drums.

#define POLY 24
#define TICK_FRAMES ((double) RATE / 140.0)

typedef struct
{
    int on;
    int channel, note;
    uint32_t phase, step;   // 32-bit phase
    int wave;               // 0 triangle, 1 square, 2 saw, 3 noise
    float level;            // as struck
    float env;              // the envelope now
    float attack, decay, sustain, release;  // per frame, and the held level
    int held;               // the key is still down
    int drum;
    float drop;             // a bass drum's fall in pitch, per frame
    uint32_t noise;
} note_t;

typedef struct
{
    const uint8_t *score;
    int length;
    int at;
    int looping;
    int playing;
    double wait;            // frames to the next event
} song_t;

static note_t notes[POLY];
static song_t song;
static int music_volume = 100;  // 0..127
static int paused;
static int channel_program[16];
static int channel_volume[16];
static int channel_pan[16];
static int channel_bend[16];
static int last_volume[16];

static uint32_t step_for(int note, int bend)
{
    // A bend of 128 is none; the ends are a whole tone either way.
    double semis = note - 69 + (bend - 128) / 64.0;
    double hz = 440.0 * __builtin_pow(2.0, semis / 12.0);
    return (uint32_t) (hz / RATE * 4294967296.0);
}

static void strike(int channel, int note, int volume)
{
    note_t *n = NULL;
    int i;

    for (i = 0; i < POLY; i++) if (!notes[i].on) { n = &notes[i]; break; }
    if (n == NULL)
    {
        // The quietest voice gives way.
        n = &notes[0];
        for (i = 1; i < POLY; i++) if (notes[i].env < n->env) n = &notes[i];
    }
    memset(n, 0, sizeof(*n));
    n->on = 1;
    n->held = 1;
    n->channel = channel;
    n->note = note;
    n->level = (volume / 127.0f) * (channel_volume[channel] / 127.0f);
    n->noise = 0x12345u + (uint32_t) note * 2654435761u;
    if (channel == 15)
    {
        n->drum = 1;
        n->held = 0;
        n->sustain = 0;
        n->attack = 1.0f;
        switch (note)
        {
            case 35: case 36:   // bass drums: a falling tone
                n->wave = 0; n->step = step_for(40, 128); n->drop = 0.99985f;
                n->decay = 1.0f / (0.25f * RATE); break;
            case 38: case 40:   // snares
                n->wave = 3; n->decay = 1.0f / (0.18f * RATE); n->level *= 0.7f; break;
            case 42: case 44:   // closed hi-hats
                n->wave = 3; n->decay = 1.0f / (0.05f * RATE); n->level *= 0.35f; break;
            case 46:            // open hi-hat
                n->wave = 3; n->decay = 1.0f / (0.25f * RATE); n->level *= 0.35f; break;
            case 49: case 52: case 55: case 57:  // cymbals
                n->wave = 3; n->decay = 1.0f / (0.9f * RATE); n->level *= 0.3f; break;
            case 41: case 43: case 45: case 47: case 48: case 50:  // toms
                n->wave = 0; n->step = step_for(note + 7, 128); n->drop = 0.99993f;
                n->decay = 1.0f / (0.3f * RATE); break;
            default:
                n->wave = 3; n->decay = 1.0f / (0.12f * RATE); n->level *= 0.4f; break;
        }
        return;
    }
    n->step = step_for(note, channel_bend[channel]);
    switch (channel_program[channel] / 8)
    {
        case 0: case 1:     // pianos, bells and mallets: struck
            n->wave = 0; n->attack = 1.0f / (0.004f * RATE); n->decay = 1.0f / (0.9f * RATE); n->sustain = 0.25f; break;
        case 2:             // organs
            n->wave = 1; n->attack = 1.0f / (0.01f * RATE); n->decay = 1.0f / (0.1f * RATE); n->sustain = 0.8f; n->level *= 0.6f; break;
        case 3:             // guitars
            n->wave = 2; n->attack = 1.0f / (0.004f * RATE); n->decay = 1.0f / (0.6f * RATE); n->sustain = 0.45f; n->level *= 0.7f; break;
        case 4:             // basses
            n->wave = 0; n->attack = 1.0f / (0.004f * RATE); n->decay = 1.0f / (0.4f * RATE); n->sustain = 0.6f; n->level *= 1.2f; break;
        case 5: case 6:     // strings and ensembles
            n->wave = 2; n->attack = 1.0f / (0.07f * RATE); n->decay = 1.0f / (0.3f * RATE); n->sustain = 0.8f; n->level *= 0.6f; break;
        case 7: case 8:     // brass and reeds
            n->wave = 1; n->attack = 1.0f / (0.02f * RATE); n->decay = 1.0f / (0.2f * RATE); n->sustain = 0.8f; n->level *= 0.55f; break;
        default:            // leads, pads and the rest
            n->wave = 2; n->attack = 1.0f / (0.01f * RATE); n->decay = 1.0f / (0.2f * RATE); n->sustain = 0.75f; n->level *= 0.6f; break;
    }
    n->release = 1.0f / (0.12f * RATE);
}

static void lift(int channel, int note)
{
    int i;
    for (i = 0; i < POLY; i++)
    {
        if (notes[i].on && notes[i].held && notes[i].channel == channel && notes[i].note == note)
        {
            notes[i].held = 0;
            notes[i].decay = notes[i].release;
            notes[i].sustain = 0;
        }
    }
}

static void silence(void)
{
    memset(notes, 0, sizeof(notes));
}

static void reset_channels(void)
{
    int i;
    for (i = 0; i < 16; i++)
    {
        channel_program[i] = 0;
        channel_volume[i] = 100;
        channel_pan[i] = 64;
        channel_bend[i] = 128;
        last_volume[i] = 100;
    }
}

// The score's events up to the next wait.
static void score_step(void)
{
    const uint8_t *s = song.score;
    int last;

    do
    {
        int event, type, channel;
        if (song.at >= song.length) { song.playing = 0; return; }
        event = s[song.at++];
        type = (event >> 4) & 7;
        channel = event & 15;
        last = event & 0x80;
        switch (type)
        {
            case 0:
                if (song.at < song.length) lift(channel, s[song.at++] & 127);
                break;
            case 1:
            {
                int note, volume = last_volume[channel];
                if (song.at >= song.length) break;
                note = s[song.at++];
                if ((note & 0x80) && song.at < song.length) volume = last_volume[channel] = s[song.at++] & 127;
                strike(channel, note & 127, volume);
                break;
            }
            case 2:
                if (song.at < song.length) channel_bend[channel] = s[song.at++];
                break;
            case 3:
                // All sounds off, all notes off and the like.
                if (song.at < song.length) song.at++;
                break;
            case 4:
            {
                int controller, value;
                if (song.at + 1 >= song.length) { song.at = song.length; break; }
                controller = s[song.at++];
                value = s[song.at++];
                if (controller == 0) channel_program[channel] = value & 127;
                else if (controller == 3) channel_volume[channel] = value & 127;
                else if (controller == 4) channel_pan[channel] = value & 127;
                break;
            }
            case 5:
                break;
            case 6:
                if (song.looping)
                {
                    song.at = 0;
                    silence();
                    reset_channels();
                }
                else
                {
                    song.playing = 0;
                }
                return;
            default:
                break;
        }
    } while (!last);

    {
        int delay = 0, byte;
        do
        {
            if (song.at >= song.length) { song.playing = 0; return; }
            byte = s[song.at++];
            delay = delay * 128 + (byte & 127);
        } while (byte & 0x80);
        song.wait += delay * TICK_FRAMES;
    }
}

static float note_sample(note_t *n)
{
    float v;

    switch (n->wave)
    {
        case 0:
        {
            int32_t p = (int32_t) n->phase;
            v = (p < 0 ? -(float) p : (float) p) / 1073741824.0f - 1.0f;
            break;
        }
        case 1:
            v = (n->phase & 0x80000000u) ? 0.6f : -0.6f;
            break;
        case 2:
            v = (int32_t) n->phase / 2147483648.0f * 0.7f;
            break;
        default:
            n->noise ^= n->noise << 13;
            n->noise ^= n->noise >> 17;
            n->noise ^= n->noise << 5;
            v = (int32_t) n->noise / 2147483648.0f;
            break;
    }
    n->phase += n->step;
    if (n->drop > 0) n->step = (uint32_t) (n->step * n->drop);

    if (n->attack > 0)
    {
        n->env += n->attack;
        if (n->env >= 1.0f) { n->env = 1.0f; n->attack = 0; }
    }
    else if (n->env > n->sustain)
    {
        n->env -= n->decay;
        if (n->env <= n->sustain)
        {
            n->env = n->sustain;
            if (n->sustain <= 0) n->on = 0;
        }
    }
    return v * n->env * n->level;
}

// ---- the mix ----

static void mix(int16_t *out, int frames)
{
    int i, c;
    float music_gain = paused ? 0.0f : music_volume / 127.0f * 0.22f;

    for (i = 0; i < frames; i++)
    {
        int32_t left = 0, right = 0;
        float ml = 0, mr = 0;

        for (c = 0; c < CHANNELS; c++)
        {
            voice_t *v = &voices[c];
            uint32_t at;
            int s;
            if (v->data == NULL) continue;
            at = v->at >> 16;
            if (at >= v->length) { v->data = NULL; continue; }
            s = ((int) v->data[at] - 128) << 8;
            left += s * v->left >> 8;
            right += s * v->right >> 8;
            v->at += v->step;
        }

        if (song.playing && !paused)
        {
            song.wait -= 1.0;
            while (song.playing && song.wait <= 0) score_step();
        }
        if (music_gain > 0)
        {
            for (c = 0; c < POLY; c++)
            {
                note_t *n = &notes[c];
                float s, p;
                if (!n->on) continue;
                s = note_sample(n);
                p = channel_pan[n->channel] / 127.0f;
                ml += s * (1.0f - p) * 2.0f;
                mr += s * p * 2.0f;
            }
            left += (int32_t) (ml * music_gain * 32767.0f);
            right += (int32_t) (mr * music_gain * 32767.0f);
        }

        left = left / 2;
        right = right / 2;
        out[i * 2] = (int16_t) (left < -32768 ? -32768 : left > 32767 ? 32767 : left);
        out[i * 2 + 1] = (int16_t) (right < -32768 ? -32768 : right > 32767 ? 32767 : right);
    }
}

// Once a frame of the game: the samples due by the clock, written out.
static void SONORA_UpdateSound(void)
{
    static int16_t buffer[MOST * 2];
    uint64_t now = now_frames();
    uint64_t due;
    int frames;

    if (!writing) return;
    if (now < written_until) return;
    due = now - written_until;
    if (due > MOST) { written_until = now - MOST; due = MOST; }
    frames = (int) due;
    if (frames <= 0) return;
    mix(buffer, frames);
    written_until += frames;
    if (write(1, buffer, (size_t) frames * 4) < 0 && errno != EAGAIN)
    {
        writing = 0;
    }
}

static snddevice_t sonora_sound_devices[] =
{
    SNDDEVICE_SB,
    SNDDEVICE_PAS,
    SNDDEVICE_GUS,
    SNDDEVICE_WAVEBLASTER,
    SNDDEVICE_SOUNDCANVAS,
    SNDDEVICE_AWE32,
};

sound_module_t DG_sound_module =
{
    sonora_sound_devices,
    arrlen(sonora_sound_devices),
    SONORA_InitSound,
    SONORA_ShutdownSound,
    SONORA_GetSfxLumpNum,
    SONORA_UpdateSound,
    SONORA_UpdateSoundParams,
    SONORA_StartSound,
    SONORA_StopSound,
    SONORA_SoundIsPlaying,
    SONORA_CacheSounds,
};

static boolean SONORA_InitMusic(void)
{
    reset_channels();
    return true;
}

static void SONORA_ShutdownMusic(void)
{
    song.playing = 0;
    silence();
}

static void SONORA_SetMusicVolume(int volume)
{
    music_volume = volume;
}

static void SONORA_PauseMusic(void)
{
    paused = 1;
}

static void SONORA_ResumeMusic(void)
{
    paused = 0;
}

// The handle is the score itself, past the header; NULL for what is not a
// MUS score.
typedef struct
{
    const uint8_t *score;
    int length;
} handle_t;

static void *SONORA_RegisterSong(void *data, int len)
{
    const uint8_t *b = data;
    handle_t *h;
    int length, start;

    if (len < 16 || b[0] != 'M' || b[1] != 'U' || b[2] != 'S' || b[3] != 0x1a) return NULL;
    length = b[4] | (b[5] << 8);
    start = b[6] | (b[7] << 8);
    if (start >= len) return NULL;
    if (start + length > len) length = len - start;
    h = malloc(sizeof(*h));
    if (h == NULL) return NULL;
    h->score = b + start;
    h->length = length;
    return h;
}

static void SONORA_UnRegisterSong(void *handle)
{
    if (handle && song.score == ((handle_t *) handle)->score)
    {
        song.playing = 0;
        song.score = NULL;
        silence();
    }
    free(handle);
}

static void SONORA_PlaySong(void *handle, boolean looping)
{
    handle_t *h = handle;
    if (h == NULL) return;
    silence();
    reset_channels();
    song.score = h->score;
    song.length = h->length;
    song.at = 0;
    song.wait = 0;
    song.looping = looping;
    song.playing = 1;
}

static void SONORA_StopSong(void)
{
    song.playing = 0;
    silence();
}

static boolean SONORA_MusicIsPlaying(void)
{
    return song.playing;
}

static void SONORA_PollMusic(void)
{
}

static snddevice_t sonora_music_devices[] =
{
    SNDDEVICE_ADLIB,
    SNDDEVICE_SB,
    SNDDEVICE_PAS,
    SNDDEVICE_GUS,
    SNDDEVICE_WAVEBLASTER,
    SNDDEVICE_SOUNDCANVAS,
    SNDDEVICE_GENMIDI,
    SNDDEVICE_AWE32,
};

music_module_t DG_music_module =
{
    sonora_music_devices,
    arrlen(sonora_music_devices),
    SONORA_InitMusic,
    SONORA_ShutdownMusic,
    SONORA_SetMusicVolume,
    SONORA_PauseMusic,
    SONORA_ResumeMusic,
    SONORA_RegisterSong,
    SONORA_UnRegisterSong,
    SONORA_PlaySong,
    SONORA_StopSong,
    SONORA_MusicIsPlaying,
    SONORA_PollMusic,
};
