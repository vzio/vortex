/* channels FILE: a server's side of a connection with several channels. Each line is a message:
 * `open`, `data ID BYTES`, `window ID BYTES` or `close ID`. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

enum state { FREE, OPEN, CLOSING };

struct channel {
    int self;
    enum state state;
    unsigned window;
    unsigned received;
    char *input;
};

static struct channel **channels;
static int channels_alloc;
static int messages, refused;

static struct channel *channel_new(void) {
    int i, found = -1;
    for (i = 0; i < channels_alloc; i++)
        if (!channels[i]) { found = i; break; }
    if (found < 0) {
        found = channels_alloc;
        channels_alloc += 3;
        channels = realloc(channels, (size_t)channels_alloc * sizeof *channels);
        for (i = found; i < channels_alloc; i++) channels[i] = NULL;
    }
    struct channel *c = calloc(1, sizeof *c);
    c->self = found;
    c->state = OPEN;
    c->window = 1000;
    c->input = calloc(1, 1);
    channels[found] = c;
    return c;
}

static struct channel *channel_lookup(int id) {
    struct channel *c;
    if (id < 0 || id > channels_alloc) {
        refused++;
        return NULL;
    }
    c = channels[id];
    if (!c) refused++;
    return c;
}

static void on_data(int id, unsigned bytes) {
    struct channel *c = channel_lookup(id);
    if (!c || c->state != OPEN) return;
    if (bytes > c->window) bytes = c->window;
    c->input = realloc(c->input, c->received + bytes + 1);
    memset(c->input + c->received, 'x', bytes);
    c->received += bytes;
    c->window -= bytes;
}

static void on_window(int id, unsigned bytes) {
    struct channel *c = channel_lookup(id);
    if (c) c->window += bytes;
}

static void on_close(int id) {
    struct channel *c = channel_lookup(id);
    if (!c) return;
    c->state = CLOSING;
    free(c->input);
    free(c);
    channels[id] = NULL;
}

static void dispatch(const char *line) {
    char what[12];
    int id = -1;
    unsigned bytes = 0;
    if (sscanf(line, "%11s %d %u", what, &id, &bytes) < 1) return;
    messages++;
    if (!strcmp(what, "open")) channel_new();
    else if (!strcmp(what, "data")) on_data(id, bytes);
    else if (!strcmp(what, "window")) on_window(id, bytes);
    else if (!strcmp(what, "close")) on_close(id);
}

int main(int argc, char **argv) {
    FILE *f = fopen(argc > 1 ? argv[1] : "messages.txt", "r");
    char line[128];
    if (!f) { perror("messages"); return 1; }
    while (fgets(line, sizeof line, f)) dispatch(line);
    fclose(f);
    for (int i = 0; i < channels_alloc; i++)
        if (channels[i]) printf("channel %d: %u bytes, window %u\n", i, channels[i]->received,
                                channels[i]->window);
    printf("%d messages, %d refused\n", messages, refused);
    return 0;
}
