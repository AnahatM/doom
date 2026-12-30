#include <iostream>
int main() {
    long long best = 0, longest = 0;
    for (long long start = 1; start < 100000; start++) {
        long long n = start, steps = 0;
        while (n != 1) { n = n % 2 == 0 ? n / 2 : 3 * n + 1; steps++; }
        if (steps > longest) { longest = steps; best = start; }
    }
    std::cout << best << " " << longest << "\n";
}
