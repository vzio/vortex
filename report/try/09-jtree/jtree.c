/* jtree FILE: runs a script that builds a tree of settings and prints it.
 *   add PATH KEY VALUE       puts a value (or `{}`, a group) at the end of the group at PATH
 *   replace PATH KEY VALUE   puts another in its place
 *   remove PATH KEY
 * PATH is `.` or keys separated by dots. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* The items of a group are a list. The first one's `prev` is the last one, so that adding at the
 * end needs no walk; the last one's `next` is NULL. */
struct item {
    struct item *next, *prev, *child;
    char key[16], value[16];
};

static struct item *new_item(const char *key, const char *value) {
    struct item *it = calloc(1, sizeof *it);
    snprintf(it->key, sizeof it->key, "%s", key);
    if (strcmp(value, "{}")) snprintf(it->value, sizeof it->value, "%s", value);
    return it;
}

static void delete_item(struct item *it) {
    while (it) {
        struct item *next = it->next;
        if (it->child) delete_item(it->child);
        free(it);
        it = next;
    }
}

static struct item *get(struct item *group, const char *key, size_t len) {
    struct item *it = group->child;
    while (it && (strlen(it->key) != len || strncmp(it->key, key, len))) it = it->next;
    return it;
}

static struct item *resolve(struct item *root, const char *path) {
    struct item *at = root;
    while (at && *path) {
        size_t len = strcspn(path, ".");
        if (len) at = get(at, path, len);
        path += len;
        if (*path == '.') path++;
    }
    return at;
}

static void add(struct item *group, struct item *it) {
    struct item *first = group->child;
    if (!first) {
        group->child = it;
        it->prev = it;
        it->next = NULL;
    } else if (first->prev) {
        struct item *last = first->prev;
        last->next = it;
        it->prev = last;
        first->prev = it;
    }
}

static struct item *detach(struct item *group, struct item *it) {
    if (it != group->child) it->prev->next = it->next;
    if (it->next) it->next->prev = it->prev;
    if (it == group->child) group->child = it->next;
    else if (!it->next) group->child->prev = it->prev;
    it->prev = it->next = NULL;
    return it;
}

static void replace(struct item *group, struct item *old, struct item *it) {
    it->next = old->next;
    it->prev = old->prev;
    if (it->next) it->next->prev = it;
    if (group->child == old) {
        group->child = it;
    } else {
        if (it->prev) it->prev->next = it;
        /* group->child->prev is the last item */
    }
    old->next = old->prev = NULL;
}

static void print(const struct item *it, int depth) {
    for (; it; it = it->next) {
        printf("%*s%s", depth * 2, "", it->key);
        if (it->child || !it->value[0]) {
            puts(":");
            print(it->child, depth + 1);
        } else {
            printf(" = %s\n", it->value);
        }
    }
}

static void run(struct item *root, char *line) {
    char what[12], path[64], key[16], value[16] = "";
    if (sscanf(line, "%11s %63s %15s %15s", what, path, key, value) < 3) return;
    struct item *group = resolve(root, path);
    if (!group) { fprintf(stderr, "no group %s\n", path); return; }
    struct item *old = get(group, key, strlen(key));
    if (!strcmp(what, "add")) add(group, new_item(key, value));
    else if (!strcmp(what, "remove") && old) delete_item(detach(group, old));
    else if (!strcmp(what, "replace") && old) replace(group, old, new_item(key, value));
}

int main(int argc, char **argv) {
    FILE *f = fopen(argc > 1 ? argv[1] : "settings.txt", "r");
    struct item root = {0};
    char line[160];
    if (!f) { perror("settings"); return 1; }
    while (fgets(line, sizeof line, f)) run(&root, line);
    fclose(f);
    print(root.child, 0);
    return 0;
}
