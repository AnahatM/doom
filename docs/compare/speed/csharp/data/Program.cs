using System.Runtime.InteropServices;
// The .NET library has no SQLite driver, so this calls SQLite directly.
Ok(Sq.sqlite3_open(":memory:", out var db), 0);
Ok(Sq.sqlite3_exec(db, "CREATE TABLE people (name TEXT PRIMARY KEY, age INTEGER)", 0, 0, 0), 0);
Ok(Sq.sqlite3_prepare_v2(db, "INSERT INTO people VALUES (?, ?)", -1, out var add, 0), 0);
for (int n = 0; n < 10000; n++)
{
    Ok(Sq.sqlite3_bind_text(add, 1, $"person {n}", -1, -1), 0); Ok(Sq.sqlite3_bind_int64(add, 2, n % 90), 0);
    Ok(Sq.sqlite3_step(add), 101); Sq.sqlite3_reset(add);
}
Ok(Sq.sqlite3_prepare_v2(db, "SELECT age FROM people WHERE name = ?", -1, out var find, 0), 0);
long sum = 0;
for (int n = 0; n < 10000; n++)
{
    Ok(Sq.sqlite3_bind_text(find, 1, $"person {n}", -1, -1), 0);
    while (Sq.sqlite3_step(find) == 100) sum += Sq.sqlite3_column_int64(find, 0);
    Sq.sqlite3_reset(find);
}
Console.WriteLine(sum);
static void Ok(int r, int want) { if (r != want) throw new InvalidOperationException($"sqlite {r}"); }
static class Sq
{
    const string L = "sqlite3";
    [DllImport(L)] public static extern int sqlite3_open([MarshalAs(UnmanagedType.LPUTF8Str)] string file, out nint db);
    [DllImport(L)] public static extern int sqlite3_exec(nint db, [MarshalAs(UnmanagedType.LPUTF8Str)] string sql, nint a, nint b, nint c);
    [DllImport(L)] public static extern int sqlite3_prepare_v2(nint db, [MarshalAs(UnmanagedType.LPUTF8Str)] string sql, int n, out nint s, nint tail);
    [DllImport(L)] public static extern int sqlite3_bind_text(nint s, int i, [MarshalAs(UnmanagedType.LPUTF8Str)] string text, int n, nint free);
    [DllImport(L)] public static extern int sqlite3_bind_int64(nint s, int i, long v);
    [DllImport(L)] public static extern int sqlite3_step(nint s);
    [DllImport(L)] public static extern int sqlite3_reset(nint s);
    [DllImport(L)] public static extern long sqlite3_column_int64(nint s, int i);
}
