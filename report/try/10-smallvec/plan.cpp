// plan FILE: a build plan. Each line is `step NAME COST`, `again` (the first step once more) or
// `last` (the last one once more). Prints the plan.
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <new>
#include <string>

struct Step {
    std::string name;
    int cost;
    int runs;
};

// A list that keeps its first N items in itself, and moves to the heap when it grows.
template <typename T, unsigned N>
class SmallList {
public:
    SmallList() : data_(reinterpret_cast<T *>(inline_)), size_(0), room_(N) {}
    ~SmallList() {
        destroy(data_, size_);
        if (!small()) std::free(data_);
    }

    unsigned size() const { return size_; }
    T &operator[](unsigned i) { return data_[i]; }
    T &back() { return data_[size_ - 1]; }

    void push_back(const T &item) {
        if (size_ >= room_) grow();
        new (data_ + size_) T(item);
        size_++;
    }

private:
    bool small() const { return data_ == reinterpret_cast<const T *>(inline_); }

    static void destroy(T *items, unsigned n) {
        for (unsigned i = 0; i < n; i++) {
            items[i].~T();
            std::memset(static_cast<void *>(&items[i]), 0xdd, sizeof(T));   // as a debug heap does
        }
    }

    void grow() {
        unsigned room = room_ * 2;
        T *items = static_cast<T *>(std::malloc(room * sizeof(T)));
        for (unsigned i = 0; i < size_; i++) new (items + i) T(std::move(data_[i]));
        destroy(data_, size_);
        if (!small()) std::free(data_);
        data_ = items;
        room_ = room;
    }

    alignas(T) char inline_[N * sizeof(T)];
    T *data_;
    unsigned size_, room_;
};

struct Plan {
    SmallList<Step, 4> steps;
    int total = 0;
};

static bool parse(const char *line, Plan &plan) {
    char name[32];
    int cost;
    if (std::sscanf(line, "step %31s %d", name, &cost) == 2) {
        plan.steps.push_back(Step{name, cost, 1});
        plan.total += cost;
    } else if (!std::strncmp(line, "again", 5)) {
        plan.steps.push_back(plan.steps[0]);
        plan.total += plan.steps[0].cost;
    } else if (!std::strncmp(line, "last", 4)) {
        plan.steps.push_back(plan.steps.back());
        plan.total += plan.steps.back().cost;
    } else {
        return false;
    }
    return true;
}

int main(int argc, char **argv) {
    FILE *f = std::fopen(argc > 1 ? argv[1] : "plan.txt", "r");
    char line[128];
    Plan plan;
    if (!f) { std::perror("plan"); return 1; }
    while (std::fgets(line, sizeof line, f)) parse(line, plan);
    std::fclose(f);
    for (unsigned i = 0; i < plan.steps.size(); i++)
        std::printf("%2u %-20s %4d\n", i + 1, plan.steps[i].name.c_str(), plan.steps[i].cost);
    std::printf("%d in all\n", plan.total);
    return 0;
}
