/* gzhead FILE: prints the headers of a stream of archives, fed to the reader in small chunks. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define EXTRA_ROOM 12
#define CHUNK 7

enum mode { MAGIC, EXLEN, EXTRA, NAME, SIZE, DONE };

struct header {
    int number;
    unsigned char extra[EXTRA_ROOM];
    unsigned extra_max;          /* room in extra */
    unsigned extra_len;          /* length of the field in the archive */
    char name[16];
    unsigned size;
};

struct reader {
    enum mode mode;
    unsigned length;             /* bytes of the field still to come */
    unsigned have;               /* bytes of the current field so far */
    const unsigned char *next;
    unsigned avail;
    struct header *head;
};

static unsigned smaller(unsigned a, unsigned b) { return a < b ? a : b; }

static void start(struct reader *r, struct header *h, int number) {
    memset(h, 0, sizeof *h);
    h->number = number;
    h->extra_max = EXTRA_ROOM;
    r->mode = MAGIC;
    r->length = 0;
    r->have = 0;
    r->head = h;
}

static int take(struct reader *r) {
    if (r->avail == 0) return -1;
    r->avail--;
    return *r->next++;
}

/* Reads what there is; returns 1 once a header is whole. */
static int feed(struct reader *r) {
    struct header *h = r->head;
    int c;
    while (r->avail) {
        switch (r->mode) {
        case MAGIC:
            c = take(r);
            if (c == 0x1f) r->mode = EXLEN;
            break;
        case EXLEN:
            c = take(r);
            r->length = h->extra_len = (unsigned)c;
            r->mode = c ? EXTRA : NAME;
            r->have = 0;
            break;
        case EXTRA: {
            unsigned copy = smaller(r->length, r->avail);
            if (copy) {
                unsigned len = h->extra_len - r->length;
                memcpy(h->extra + len, r->next,
                       len + copy > h->extra_max ? h->extra_max - len : copy);
                r->avail -= copy;
                r->next += copy;
                r->length -= copy;
            }
            if (r->length == 0) { r->mode = NAME; r->have = 0; }
            break;
        }
        case NAME:
            c = take(r);
            if (r->have < sizeof h->name - 1) h->name[r->have++] = (char)c;
            if (c == 0) { r->mode = SIZE; r->have = 0; }
            break;
        case SIZE:
            c = take(r);
            h->size = (h->size << 8) | (unsigned)c;
            if (++r->have == 2) { r->mode = DONE; return 1; }
            break;
        case DONE:
            return 1;
        }
    }
    return 0;
}

int main(int argc, char **argv) {
    FILE *f = fopen(argc > 1 ? argv[1] : "archives.bin", "rb");
    if (!f) { perror("open"); return 1; }
    static struct header heads[32];
    struct reader r = {0};
    unsigned char chunk[CHUNK];
    int n = 0;
    start(&r, &heads[0], 0);
    for (;;) {
        r.avail = (unsigned)fread(chunk, 1, CHUNK, f);
        if (r.avail == 0) break;
        r.next = chunk;
        while (r.avail && feed(&r)) {
            n++;
            start(&r, &heads[n], n);
        }
    }
    fclose(f);
    for (int i = 0; i < n; i++)
        printf("%2d  %-12s %5u bytes  %3u of extra (room for %u)\n", heads[i].number,
               heads[i].name, heads[i].size, heads[i].extra_len, heads[i].extra_max);
    return 0;
}
