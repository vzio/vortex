/* noproxy FILE: which hosts are reached without the proxy. The first line of the file is the list
 * (separated by commas or spaces), the others are hosts. "example.com" and ".example.com" stand
 * for the domain and everything in it. */
#include <ctype.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <strings.h>

struct counts { int direct, proxy; };

static size_t trim_dot(const char *text, size_t len) {
    if (len && text[len - 1] == '.') len--;
    return len;
}

static int is_address(const char *name) {
    for (; *name; name++)
        if (!isdigit((unsigned char)*name) && *name != '.') return 0;
    return 1;
}

static int match_address(const char *name, const char *token, size_t len) {
    return strlen(name) == len && !strncmp(name, token, len);
}

static int match_host(const char *name, size_t namelen, const char *token, size_t tokenlen) {
    tokenlen = trim_dot(token, tokenlen);
    if (tokenlen && token[0] == '.') {
        token++;
        tokenlen--;
    }
    if (tokenlen == namelen)
        return !strncasecmp(token, name, namelen);
    if (tokenlen < namelen) {
        const char *tail = name + (namelen - tokenlen);
        return !strncasecmp(token, tail, tokenlen);
    }
    return 0;
}

static int skips_proxy(const char *name, const char *list) {
    size_t namelen = trim_dot(name, strlen(name));
    int address = is_address(name);
    const char *p = list;
    if (!strcmp(list, "*")) return 1;
    while (*p) {
        while (*p == ' ' || *p == ',') p++;
        const char *token = p;
        while (*p && *p != ' ' && *p != ',') p++;
        size_t tokenlen = (size_t)(p - token);
        if (!tokenlen) continue;
        int match = address ? match_address(name, token, tokenlen)
                            : match_host(name, namelen, token, tokenlen);
        if (match) return 1;
    }
    return 0;
}

int main(int argc, char **argv) {
    FILE *f = fopen(argc > 1 ? argv[1] : "hosts.txt", "r");
    char list[512], host[256];
    struct counts counts = {0, 0};
    if (!f || !fgets(list, sizeof list, f)) { perror("hosts"); return 1; }
    list[strcspn(list, "\n")] = 0;
    while (fgets(host, sizeof host, f)) {
        host[strcspn(host, "\n")] = 0;
        if (!*host) continue;
        int direct = skips_proxy(host, list);
        if (direct) counts.direct++; else counts.proxy++;
        printf("%-28s %s\n", host, direct ? "direct" : "proxy");
    }
    printf("%d direct, %d through the proxy\n", counts.direct, counts.proxy);
    return 0;
}
