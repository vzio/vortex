/* squeeze FILE: compresses a file block by block. Main reads the blocks into a queue, two threads
 * take them out and compress them (runs of a byte become a count), main writes the total. */
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#define THREADS 2
#define BLOCK 64
#define ROOM 4

struct block { int number, length; unsigned char data[BLOCK]; };

struct queue {
    struct block *blocks[ROOM];
    int head, tail, full, empty;
    pthread_mutex_t *lock;
    pthread_cond_t *not_full, *not_empty;
};

static int all_read;
static int written[256];
static pthread_mutex_t out_lock = PTHREAD_MUTEX_INITIALIZER;
static int blocks_done;

static struct queue *queue_new(void) {
    struct queue *q = calloc(1, sizeof *q);
    q->empty = 1;
    q->lock = malloc(sizeof *q->lock);
    pthread_mutex_init(q->lock, NULL);
    q->not_full = malloc(sizeof *q->not_full);
    pthread_cond_init(q->not_full, NULL);
    q->not_empty = malloc(sizeof *q->not_empty);
    pthread_cond_init(q->not_empty, NULL);
    return q;
}

static void queue_delete(struct queue *q) {
    pthread_mutex_destroy(q->lock);
    free(q->lock);
    q->lock = NULL;
    free(q->not_full);
    q->not_full = NULL;
    free(q->not_empty);
    q->not_empty = NULL;
}

static void put(struct queue *q, struct block *b) {
    q->blocks[q->tail] = b;
    q->tail = (q->tail + 1) % ROOM;
    q->full = q->tail == q->head;
    q->empty = 0;
}

static struct block *get(struct queue *q) {
    struct block *b = q->blocks[q->head];
    q->head = (q->head + 1) % ROOM;
    q->empty = q->head == q->tail;
    q->full = 0;
    return b;
}

static int compress(const struct block *b) {
    int out = 0;
    for (int i = 0; i < b->length;) {
        int run = 1;
        while (i + run < b->length && b->data[i + run] == b->data[i]) run++;
        out += 2;
        i += run;
    }
    usleep(400);
    return out;
}

static void *consumer(void *arg) {
    struct queue *q = arg;
    for (;;) {
        pthread_mutex_lock(q->lock);
        while (q->empty) {
            if (all_read) {
                pthread_mutex_unlock(q->lock);
                return NULL;
            }
            struct timespec until;
            clock_gettime(CLOCK_REALTIME, &until);
            until.tv_nsec += 2000000;
            if (until.tv_nsec >= 1000000000) { until.tv_sec++; until.tv_nsec -= 1000000000; }
            pthread_cond_timedwait(q->not_empty, q->lock, &until);
        }
        struct block *b = get(q);
        pthread_cond_signal(q->not_full);
        pthread_mutex_unlock(q->lock);
        int size = compress(b);
        pthread_mutex_lock(&out_lock);
        written[b->number] = size;
        blocks_done++;
        pthread_mutex_unlock(&out_lock);
        free(b);
        usleep(300);                        /* shows the progress */
    }
}

static int produce(struct queue *q, FILE *f) {
    int number = 0;
    for (;;) {
        struct block *b = malloc(sizeof *b);
        b->length = (int)fread(b->data, 1, BLOCK, f);
        if (b->length == 0) { free(b); break; }
        b->number = number++;
        pthread_mutex_lock(q->lock);
        while (q->full) pthread_cond_wait(q->not_full, q->lock);
        put(q, b);
        pthread_mutex_unlock(q->lock);
        pthread_cond_signal(q->not_empty);
    }
    pthread_mutex_lock(q->lock);
    all_read = 1;
    pthread_mutex_unlock(q->lock);
    pthread_cond_broadcast(q->not_empty);
    return number;
}

static int write_total(int blocks) {
    int total = 0;
    for (int i = 0; i < blocks; i++) {
        while (!written[i]) usleep(100);
        total += written[i];
    }
    return total;
}

int main(int argc, char **argv) {
    FILE *f = fopen(argc > 1 ? argv[1] : "input.dat", "rb");
    pthread_t threads[THREADS];
    if (!f) { perror("input"); return 1; }
    struct queue *q = queue_new();
    for (int i = 0; i < THREADS; i++) pthread_create(&threads[i], NULL, consumer, q);
    int blocks = produce(q, f);
    int total = write_total(blocks);
    queue_delete(q);
    printf("%d blocks, %d bytes\n", blocks, total);
    fflush(stdout);
    for (int i = 0; i < THREADS; i++) pthread_join(threads[i], NULL);
    return 0;
}
