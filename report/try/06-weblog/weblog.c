/* weblog [REQUESTS]: a server's worker threads handle requests and write a line each to the access
 * log, through a buffer. `weblog` then checks the log (access.log). */
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#define WORKERS 4
#define BUFFER 256

struct log {
    FILE *file;
    pthread_mutex_t lock;
    size_t used;
    char data[BUFFER];
};

struct worker { pthread_t thread; int id, requests; long bytes; struct log *log; };

static unsigned hash(unsigned x) { x ^= x >> 7; x *= 2654435761u; return x ^ (x >> 13); }

static void flush_log(struct log *log) {
    if (log->used > 0) {
        fwrite(log->data, 1, log->used, log->file);
        log->used = 0;
    }
}

static void write_log(struct log *log, const char *line, size_t len) {
    if (len + log->used > BUFFER) {
        pthread_mutex_lock(&log->lock);
        flush_log(log);
        pthread_mutex_unlock(&log->lock);
    }
    if (len >= BUFFER) {
        pthread_mutex_lock(&log->lock);
        fwrite(line, 1, len, log->file);
        pthread_mutex_unlock(&log->lock);
        return;
    }
    char *at = &log->data[log->used];
    for (size_t i = 0; i < len; i++) {
        at[i] = line[i];
        if (i % 16 == 0) usleep(20);        /* a slow machine */
    }
    log->used += len;
}

static void handle(struct worker *w, int request) {
    char line[96];
    unsigned size = hash((unsigned)(w->id * 1000 + request)) % 5000;
    int len = snprintf(line, sizeof line, "worker=%d request=%03d status=200 bytes=%u\n", w->id,
                       request, size);
    w->bytes += size;
    write_log(w->log, line, (size_t)len);
    usleep(50 + size % 100);
}

static void *work(void *arg) {
    struct worker *w = arg;
    for (int i = 0; i < w->requests; i++) handle(w, i);
    return NULL;
}

static int check(const char *path, int expected) {
    FILE *f = fopen(path, "r");
    char line[512], end;
    int good = 0, bad = 0, a, b, s;
    unsigned c;
    while (f && fgets(line, sizeof line, f)) {
        if (strlen(line) < 60 &&
            sscanf(line, "worker=%d request=%d status=%d bytes=%u%c", &a, &b, &s, &c, &end) == 5 &&
            end == '\n')
            good++;
        else
            bad++;
    }
    if (f) fclose(f);
    printf("%d lines expected, %d good, %d broken\n", expected, good, bad);
    return good == expected && !bad;
}

int main(int argc, char **argv) {
    int requests = argc > 1 ? atoi(argv[1]) : 25;
    static struct log log = {.lock = PTHREAD_MUTEX_INITIALIZER};
    struct worker workers[WORKERS];
    log.file = fopen("access.log", "w");
    for (int i = 0; i < WORKERS; i++) {
        workers[i] = (struct worker){.id = i, .requests = requests, .log = &log};
        pthread_create(&workers[i].thread, NULL, work, &workers[i]);
    }
    for (int i = 0; i < WORKERS; i++) pthread_join(workers[i].thread, NULL);
    flush_log(&log);
    fclose(log.file);
    return check("access.log", WORKERS * requests) ? 0 : 1;
}
