# Builds sonora-doom for a player. Run through scripts/build-doom.sh, which
# names the compiler (CC) and where the result goes (OUT). The same file
# builds for this computer with CC=cc, for tests.

ENGINE = ../engine/doomgeneric
OUT ?= build
OBJDIR = $(OUT)/obj

CC ?= cc
CFLAGS += -O2 -DFEATURE_SOUND -DDOOMGENERIC_RESX=320 -DDOOMGENERIC_RESY=200 -I. -I$(ENGINE) -w
LDFLAGS += -O2 -s

SRC_DOOM = dummy am_map doomdef doomstat dstrings d_event d_items d_iwad d_loop d_main d_mode d_net f_finale f_wipe \
	g_game hu_lib hu_stuff info i_cdmus i_endoom i_joystick i_scale i_sound i_system i_timer memio m_argv m_bbox \
	m_cheat m_config m_controls m_fixed m_menu m_misc m_random p_ceilng p_doors p_enemy p_floor p_inter p_lights \
	p_map p_maputl p_mobj p_plats p_pspr p_saveg p_setup p_sight p_spec p_switch p_telept p_tick p_user r_bsp \
	r_data r_draw r_main r_plane r_segs r_sky r_things sha1 sounds statdump st_lib st_stuff s_sound tables \
	v_video wi_stuff w_checksum w_file w_main w_wad z_zone w_file_stdc i_input i_video doomgeneric
SRC_OURS = doomgeneric_sonora i_sonorasound

# The engine's I_Quit is set aside for the platform layer's own.
$(OBJDIR)/i_system.o: CFLAGS += -DI_Quit=I_Quit_engine

OBJS = $(addprefix $(OBJDIR)/, $(addsuffix .o, $(SRC_DOOM) $(SRC_OURS)))

all: $(OUT)/sonora-doom

$(OUT)/sonora-doom: $(OBJS)
	$(CC) $(LDFLAGS) $(OBJS) -o $@ -lm

$(OBJS): | $(OBJDIR)

$(OBJDIR):
	mkdir -p $(OBJDIR)

$(OBJDIR)/%.o: $(ENGINE)/%.c
	$(CC) $(CFLAGS) -c $< -o $@

$(OBJDIR)/%.o: %.c
	$(CC) $(CFLAGS) -c $< -o $@
