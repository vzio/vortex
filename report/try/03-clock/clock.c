/* clock FILE: turns the day counters of a device's log (days since 1 January 1980, the first is 1)
 * into dates. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define ORIGIN 1980

struct date { int year, month, day, weekday; };
struct entry { char what[24]; int days; struct date date; };

static const int month_days[] = {31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31};
static const char *weekdays[] = {"Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"};

static int is_leap(int year) {
    return (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
}

static int weekday_of(int days) { return (days + 1) % 7; }

static int to_date(int days, struct date *date) {
    int year = ORIGIN;
    date->weekday = weekday_of(days);
    while (days > 365) {
        if (is_leap(year)) {
            if (days > 366) {
                days -= 366;
                year += 1;
            }
        } else {
            days -= 365;
            year += 1;
        }
    }
    date->year = year;
    int month = 0;
    while (month < 11) {
        int length = month_days[month];
        if (month == 1 && is_leap(year)) length++;
        if (days <= length) break;
        days -= length;
        month++;
    }
    date->month = month + 1;
    date->day = days;
    return 0;
}

static int load(const char *path, struct entry *entries, int max) {
    FILE *f = fopen(path, "r");
    int n = 0;
    if (!f) { perror(path); exit(1); }
    while (n < max && fscanf(f, "%23s %d", entries[n].what, &entries[n].days) == 2) n++;
    fclose(f);
    return n;
}

int main(int argc, char **argv) {
    static struct entry entries[256];
    int n = load(argc > 1 ? argv[1] : "device.log", entries, 256);
    for (int i = 0; i < n; i++) to_date(entries[i].days, &entries[i].date);
    for (int i = 0; i < n; i++) {
        struct date *d = &entries[i].date;
        printf("%-10s %s %04d-%02d-%02d\n", entries[i].what, weekdays[d->weekday], d->year,
               d->month, d->day);
    }
    return 0;
}
