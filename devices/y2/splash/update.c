/* SPDX-License-Identifier: AGPL-3.0-only
 * What a Y2 shows while its recovery system puts another system on it
 * (devices/y2/scripts/flash-system.sh): the wordmark, what is going on, a
 * bar, and how long it will take.
 *
 * It takes the place of Y2Linux's own program for this in the recovery
 * image, /sbin/y2-recovery-ui, and is told what to show as that one is, by
 * three files in /run/y2 which Y2Linux's recovery script and its installer
 * write:
 *
 *   recovery-screen    a title and the lines under it
 *   recovery-step      what the script is at, before the installer starts
 *   recovery-progress  the installer's "PERCENT STEP SECONDS-LEFT"
 *
 * While a step or the progress is newer than the title, something is under
 * way, and it is shown with the bar. When the title is newer, the script has
 * the word: how it ended, or what someone has to do about it. The installer
 * doesn't wait for this program or look after it. */
#define main splash_main
#include "splash.c"
#undef main
#include <limits.h>

/* The title and the first lines are where those of a failed start are. */
#define TITLE_ON 242.0f
#define LINE_ON 268.0f
#define LINE_APART 20.0f
#define LINES 5u
#define BAR_ON 288u
#define STEP_ON 316.0f
#define LEFT_ON 338.0f
/* Everything from here down is drawn again each time; the wordmark is not. */
#define CHANGES_FROM 220u
#define FRAME_MS 66

/* One of the files, and when it was written. */
typedef struct { char text[512]; struct timespec at; } Told;
static Told title, step, progress_told;

/* A file caught between being emptied and being written stays as it was. */
static void read_told(const char *name, Told *told) {
    char text[sizeof(told->text)];
    struct stat st;
    int fd = openat(dirfd, name, O_RDONLY|O_CLOEXEC|O_NOFOLLOW);
    if (fd < 0) return;
    ssize_t n = fstat(fd, &st) ? -1 : read(fd, text, sizeof(text) - 1);
    close(fd);
    if (n <= 0) return;
    text[n] = 0;
    memcpy(told->text, text, (size_t)n + 1);
    told->at = st.st_mtim;
}
static bool newer(const Told *a, const Told *b) {
    return a->at.tv_sec != b->at.tv_sec ? a->at.tv_sec > b->at.tv_sec : a->at.tv_nsec > b->at.tv_nsec;
}

/* The installer's steps in words. */
static const char *step_words(const char *name) {
    static const struct { const char *name, *words; } steps[] = {
        {"verify", "Checking the update"},
        {"backup", "Keeping a copy of the old system"},
        {"system", "Installing the new system"},
        {"check", "Checking the new system"},
        {"boot", "Finishing up"},
        {"restore", "Putting the old system back"},
    };
    for (size_t i = 0; i < sizeof(steps) / sizeof(steps[0]); i++)
        if (!strcmp(steps[i].name, name)) return steps[i].words;
    return "";
}
static void left_words(char *out, size_t size, unsigned seconds) {
    if (seconds >= 90) snprintf(out, size, "About %u minutes left", (seconds + 30) / 60);
    else if (seconds > 55) snprintf(out, size, "About a minute left");
    else if (seconds > 7) snprintf(out, size, "About %u seconds left", (seconds + 4) / 5 * 5);
    else snprintf(out, size, "A few seconds left");
}

static void centered(Display *d, const rb_font *font, uint32_t rgb, const char *line, float on) {
    line_draw(d, font, rgb, 255, line, RB_VERSION_CENTER - line_width(font, line) / 2.0f, on);
}
/* Words with three dots after them that light up one after another, a round
 * a second, as the app has them (`draw_going` in ui/src/splash.rs). */
static void going(Display *d, const char *words, float on, uint64_t now) {
    float wide = line_width(&rb_line, words), dot = line_width(&rb_line, ".");
    float left = RB_VERSION_CENTER - (wide + dot * 3.0f) / 2.0f;
    line_draw(d, &rb_line, RB_LINE_RGB, 255, words, left, on);
    for (unsigned n = 0; n < 3; n++) {
        float t = (float)((now + 1000 - n * 250) % 1000) / 1000.0f;
        float lit = t < 0.12f ? t / 0.12f : fmaxf(0.0f, 1.0f - (t - 0.12f) / 0.7f);
        line_draw(d, &rb_line, RB_LINE_RGB, (unsigned)(255.0f * (0.2f + 0.8f * lit)), ".", left + wide + dot * (float)n, on);
    }
}

/* One picture of the screen, from what the files say now. */
static void picture(Display *d, uint64_t now) {
    static Progress filled;
    static char counted[sizeof(progress_told.text)];
    static uint64_t counted_at;
    static unsigned told_left, left = UINT_MAX;

    read_told("recovery-screen", &title);
    read_told("recovery-step", &step);
    read_told("recovery-progress", &progress_told);
    bool installing = progress_told.text[0] && newer(&progress_told, &title);
    bool under_way = installing || newer(&step, &title);

    unsigned oy = (d->height - 360) / 2;
    rect(d, 0, oy + CHANGES_FROM, d->width, 360 - CHANGES_FROM, BG);
    const char *from = title.text;
    for (unsigned n = 0; *from && n <= LINES;) {
        size_t size = strcspn(from, "\n");
        char line[64];
        snprintf(line, sizeof(line), "%.*s", (int)(size < sizeof(line) ? size : sizeof(line) - 1), from);
        from += size;
        if (*from) from++;
        /* An empty line is a gap, but not right under the title. */
        if (n == 1 && !size) continue;
        if (n == 0) centered(d, &rb_heading, RB_HEADING_RGB, line, TITLE_ON);
        /* The bar has the place of all lines but the first. */
        else if (n == 1 || !under_way) centered(d, &rb_line, RB_LINE_RGB, line, LINE_ON + LINE_APART * (float)(n - 1));
        n++;
    }
    if (!under_way) return;

    unsigned percent = 0, seconds = 0;
    char name[32] = "";
    int parts = installing ? sscanf(progress_told.text, "%u %31s %u", &percent, name, &seconds) : 0;
    filled.target = (percent < 100 ? percent : 100) * RB_BAR_W * FILL_UNIT / 100;
    /* Putting the old system back is counted from the beginning. */
    if (filled.shown > filled.target) filled.shown = filled.target;
    progress_step(&filled);
    bar(d, BAR_ON, filled.shown);

    const char *words = installing ? step_words(name) : "Preparing storage";
    if (*words) going(d, words, STEP_ON, now);
    if (parts == 3) {
        /* Counted on between the installer's reports. What is shown goes up
         * only when there is much more to do than it seemed. */
        if (strcmp(counted, progress_told.text)) {
            memcpy(counted, progress_told.text, sizeof(counted));
            told_left = seconds;
            counted_at = now;
        }
        unsigned gone = (unsigned)((now - counted_at) / 1000);
        unsigned is = told_left > gone ? told_left - gone : 0;
        if (left == UINT_MAX || is < left || is > left + 10) left = is;
        char line[40];
        left_words(line, sizeof(line), left);
        centered(d, &rb_small, RB_LINE_RGB, line, LEFT_ON);
    }
}
/* The page starts as the ground with the wordmark on it. */
static void begin(Display *page) {
    rect(page, 0, 0, page->width, page->height, BG);
    blit(page, &rb_mark);
}

#ifdef UPDATE_PREVIEW
/* On a computer, to look at a picture of it: update-preview OUT.ppm FOLDER
 * SECONDS, with the three files in FOLDER, that long after they were read. */
int main(int argc, char **argv) {
    if (argc != 4 || (dirfd = open(argv[2], O_RDONLY|O_DIRECTORY|O_CLOEXEC)) < 0) return 2;
    static uint32_t pixels[480 * 360];
    Display page = {.fd = -1, .width = 480, .height = 360, .pitch = 480 * 4, .pixels = (uint8_t *)pixels};
    begin(&page);
    for (uint64_t now = 0; now <= strtoull(argv[3], NULL, 10) * 1000; now += FRAME_MS) picture(&page, now);
    FILE *out = fopen(argv[1], "wb");
    if (!out) return 1;
    fprintf(out, "P6\n480 360\n255\n");
    for (unsigned i = 0; i < 480 * 360; i++) {
        unsigned char rgb[3] = {(unsigned char)(pixels[i] >> 16), (unsigned char)(pixels[i] >> 8), (unsigned char)pixels[i]};
        fwrite(rgb, 3, 1, out);
    }
    return fclose(out) ? 1 : 0;
}
#else
int main(void) {
    Display d = {.fd = -1};
    logfd = open("/dev/kmsg", O_WRONLY|O_CLOEXEC);
    devfd = open("/dev", O_RDONLY|O_DIRECTORY|O_CLOEXEC);
    dirfd = open("/run/y2", O_RDONLY|O_DIRECTORY|O_CLOEXEC);
    if (devfd < 0 || dirfd < 0) return 1;
    /* The display's module is loaded while the script gets going. */
    for (unsigned tries = 0; display_open(&d); tries++) {
        if (tries == 300) { event("update_unavailable", errno); return 1; }
        poll(NULL, 0, 100);
    }
    if (d.width < 480 || d.height < 360) return 1;

    /* Drawn in memory, and only the rows that came out different are put on
     * the screen, so that nothing half drawn is ever seen. */
    size_t row = d.width * 4;
    Display page = {.fd = -1, .width = d.width, .height = d.height, .pitch = (uint32_t)row};
    uint8_t *shown = calloc(d.height, row);
    page.pixels = calloc(d.height, row);
    if (!shown || !page.pixels) return 1;
    begin(&page);
    for (bool visible = false;;) {
        picture(&page, now_ms());
        for (unsigned y = 0; y < d.height; y++) {
            const uint8_t *drawn = page.pixels + y * row;
            if (visible && !memcmp(shown + y * row, drawn, row)) continue;
            memcpy(shown + y * row, drawn, row);
            memcpy(d.pixels + (size_t)y * d.pitch, drawn, row);
        }
        if (!visible) {
            if (show(&d)) { event("update_unavailable", errno); return 1; }
            visible = true;
            event("update_visible", 0);
        }
        poll(NULL, 0, FRAME_MS);
    }
}
#endif
