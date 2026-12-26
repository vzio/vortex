/* runas FILE: each line is a request, `user|word|word...`, with the special characters of the words
 * escaped by a backslash. Prints the command line each request asks for. */
#include <ctype.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define MAX_WORDS 8

struct request {
    char user[12];
    char *words[MAX_WORDS + 1];
    int count;
};

/* Request texts live in one arena, one behind the other. */
static char arena[4096];
static size_t used;

static char *keep(const char *text, size_t len) {
    char *at = arena + used;
    memcpy(at, text, len);
    at[len] = 0;
    used += len + 1;
    return at;
}

static void parse(char *line, struct request *r) {
    char *bar = strchr(line, '|');
    *bar = 0;
    snprintf(r->user, sizeof r->user, "%s", line);
    r->count = 0;
    for (char *p = bar + 1; p && r->count < MAX_WORDS;) {
        char *end = strchr(p, '|');
        r->words[r->count++] = keep(p, end ? (size_t)(end - p) : strlen(p));
        p = end ? end + 1 : NULL;
    }
    r->words[r->count] = NULL;
}

/* The words of the request as one line, separated by spaces, without the backslashes. */
static char *join(const struct request *r) {
    size_t size = 0;
    char *const *av;
    for (av = r->words; *av; av++) size += strlen(*av) + 1;
    char *args = malloc(size * 4 + 64);
    char *to = args;
    for (av = r->words; *av; av++) {
        for (char *from = *av; *from;) {
            if (from[0] == '\\' && !isspace((unsigned char)from[1])) from++;
            *to++ = *from++;
        }
        *to++ = ' ';
    }
    *--to = 0;
    return args;
}

/* What would be shown: nothing is cut at the end of a word. */
static void show(int number, const struct request *r, const char *args) {
    printf("%2d %-8s %3zu ", number, r->user, strlen(args));
    puts(args);
}

int main(int argc, char **argv) {
    FILE *f = fopen(argc > 1 ? argv[1] : "requests.txt", "r");
    static struct request requests[64];
    char line[256];
    int n = 0;
    if (!f) { perror("requests"); return 1; }
    while (n < 64 && fgets(line, sizeof line, f)) {
        line[strcspn(line, "\n")] = 0;
        if (strchr(line, '|')) parse(line, &requests[n++]);
    }
    fclose(f);
    for (int i = 0; i < n; i++) {
        char *args = join(&requests[i]);
        show(i + 1, &requests[i], args);
        free(args);
    }
    return 0;
}
