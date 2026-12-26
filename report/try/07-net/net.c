/* net: a small network layer. One thread opens and closes sockets while main shuts the layer down
 * after a while. It should end with "closed N sockets". */
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#define MAX_SOCKETS 16

struct sock { int open, group; pthread_mutex_t lock; long sent; };

static struct sock sockets[MAX_SOCKETS];
static pthread_mutex_t list_lock = PTHREAD_MUTEX_INITIALIZER;
static int running, open_count, closed_total;

static void lock(pthread_mutex_t *m) { pthread_mutex_lock(m); }
static void unlock(pthread_mutex_t *m) { pthread_mutex_unlock(m); }

static int net_open(int group) {
    int found = -1;
    lock(&list_lock);
    for (int i = 0; running && i < MAX_SOCKETS; i++)
        if (!sockets[i].open) {
            sockets[i].open = 1;
            sockets[i].group = group;
            sockets[i].sent = 0;
            open_count++;
            found = i;
            break;
        }
    unlock(&list_lock);
    return found;
}

static void net_send(int id, long bytes) {
    struct sock *s = &sockets[id];
    lock(&s->lock);
    if (s->open) s->sent += bytes;
    unlock(&s->lock);
}

static void release(int id) {
    lock(&list_lock);
    sockets[id].open = 0;
    open_count--;
    closed_total++;
    unlock(&list_lock);
}

static void net_close(int id) {
    struct sock *s = &sockets[id];
    lock(&s->lock);
    if (s->open) {
        if (s->sent > 0) usleep(3000);      /* waits for the last bytes to go */
        release(id);
    }
    unlock(&s->lock);
}

static void net_shutdown(void) {
    lock(&list_lock);
    running = 0;
    for (int i = 0; i < MAX_SOCKETS; i++) {
        struct sock *s = &sockets[i];
        if (!s->open) continue;
        lock(&s->lock);
        s->open = 0;
        open_count--;
        closed_total++;
        unlock(&s->lock);
    }
    unlock(&list_lock);
}

static void *client(void *arg) {
    int rounds = *(int *)arg;
    for (int r = 0; r < rounds; r++) {
        int ids[4];
        for (int i = 0; i < 4; i++) {
            ids[i] = net_open(r % 3);
            if (ids[i] < 0) return NULL;
            net_send(ids[i], 100 + r);
        }
        for (int i = 0; i < 4; i++) net_close(ids[i]);
    }
    return NULL;
}

static void *ticker(void *arg) {
    (void)arg;
    for (int i = 0; running && i < 200; i++) usleep(1000);
    return NULL;
}

int main(void) {
    pthread_t a, b;
    int rounds = 40;
    for (int i = 0; i < MAX_SOCKETS; i++) pthread_mutex_init(&sockets[i].lock, NULL);
    running = 1;
    pthread_create(&a, NULL, client, &rounds);
    pthread_create(&b, NULL, ticker, NULL);
    usleep(20000);
    net_shutdown();
    pthread_join(a, NULL);
    pthread_join(b, NULL);
    printf("closed %d sockets, %d still open\n", closed_total, open_count);
    return 0;
}
