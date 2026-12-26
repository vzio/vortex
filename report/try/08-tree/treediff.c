/* treediff OLD NEW: compares two trees of files and prints what changed, each folder with the short
 * names of its two versions. A tree file has a line for each entry: depth, name, hash (a folder's
 * hash is that of what it holds). */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define MAX_ENTRIES 256

struct node {
    char name[24];
    unsigned long long hash;
    int depth;
    struct node *child, *next;
};

struct options { int width, folders, files; };

static struct node pool[MAX_ENTRIES];
static int pooled;

static struct node *load(const char *path) {
    FILE *f = fopen(path, "r");
    struct node *last[16] = {0}, *root = NULL;
    int depth;
    char name[24];
    unsigned long long hash;
    if (!f) { perror(path); exit(1); }
    while (fscanf(f, "%d %23s %llx", &depth, name, &hash) == 3) {
        struct node *n = &pool[pooled++];
        strcpy(n->name, name);
        n->hash = hash;
        n->depth = depth;
        if (depth == 0) root = n;
        else if (last[depth] && last[depth]->depth == depth) last[depth]->next = n;
        else last[depth - 1]->child = n;
        last[depth] = n;
        for (int d = depth + 1; d < 16; d++) last[d] = NULL;
    }
    fclose(f);
    return root;
}

/* The first digits of a hash. */
static const char *abbrev(unsigned long long hash, int width) {
    static char buffers[2][20];
    static int next;
    char *out = buffers[next];
    next = (next + 1) % 2;
    snprintf(out, 20, "%016llx", hash);
    out[width] = 0;
    return out;
}

static struct node *find(struct node *list, const char *name) {
    for (; list; list = list->next)
        if (!strcmp(list->name, name)) return list;
    return NULL;
}

static int count(const struct node *n) {
    int total = 0;
    for (n = n->child; n; n = n->next) total += n->child ? count(n) : 1;
    return total;
}

static void indent(int depth) { printf("%*s", depth * 2, ""); }

static int diff(struct node *old, struct node *new, struct options *opt) {
    int changes = 0;
    if (old->hash == new->hash) return 0;
    if (!old->child && !new->child) {
        indent(new->depth);
        printf("~ %s\n", new->name);
        opt->files++;
        return 1;
    }
    const char *from = abbrev(old->hash, opt->width);
    const char *to = abbrev(new->hash, opt->width);
    for (struct node *n = new->child; n; n = n->next) {
        struct node *o = find(old->child, n->name);
        if (o) {
            changes += diff(o, n, opt);
        } else {
            indent(n->depth);
            printf("+ %s (%d files)\n", n->name, n->child ? count(n) : 1);
            changes++;
        }
    }
    for (struct node *o = old->child; o; o = o->next)
        if (!find(new->child, o->name)) {
            indent(o->depth);
            printf("- %s\n", o->name);
            changes++;
        }
    indent(new->depth);
    printf("%s/ %s..%s %d changes\n", new->name, from, to, changes);
    opt->folders++;
    return changes;
}

int main(int argc, char **argv) {
    struct options opt = {.width = 6};
    struct node *old = load(argc > 1 ? argv[1] : "old.tree");
    struct node *new = load(argc > 2 ? argv[2] : "new.tree");
    int changes = diff(old, new, &opt);
    printf("%d changes in %d folders\n", changes, opt.folders);
    return 0;
}
