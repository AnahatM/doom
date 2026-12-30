#include <iostream>
#include <stdexcept>
#include <string>
#include "sqlite3.h"
static void ok(int r, int want) { if (r != want) throw std::runtime_error("sqlite " + std::to_string(r)); }
int main() {
    sqlite3 *db; sqlite3_stmt *in, *out; long long sum = 0;
    ok(sqlite3_open(":memory:", &db), SQLITE_OK);
    ok(sqlite3_exec(db, "CREATE TABLE people (name TEXT PRIMARY KEY, age INTEGER)", nullptr, nullptr, nullptr), SQLITE_OK);
    ok(sqlite3_prepare_v2(db, "INSERT INTO people VALUES (?, ?)", -1, &in, nullptr), SQLITE_OK);
    for (int n = 0; n < 10000; n++) {
        std::string name = "person " + std::to_string(n);
        ok(sqlite3_bind_text(in, 1, name.c_str(), -1, SQLITE_TRANSIENT), SQLITE_OK); ok(sqlite3_bind_int64(in, 2, n % 90), SQLITE_OK);
        ok(sqlite3_step(in), SQLITE_DONE); sqlite3_reset(in);
    }
    ok(sqlite3_prepare_v2(db, "SELECT age FROM people WHERE name = ?", -1, &out, nullptr), SQLITE_OK);
    for (int n = 0; n < 10000; n++) {
        std::string name = "person " + std::to_string(n);
        ok(sqlite3_bind_text(out, 1, name.c_str(), -1, SQLITE_TRANSIENT), SQLITE_OK);
        while (sqlite3_step(out) == SQLITE_ROW) sum += sqlite3_column_int64(out, 0);
        sqlite3_reset(out);
    }
    std::cout << sum << "\n";
}
