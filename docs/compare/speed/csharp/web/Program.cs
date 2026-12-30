using System.Net;
using System.Runtime.InteropServices;
using System.Text;
Ok(Sq.sqlite3_open(":memory:", out var db), 0);
Ok(Sq.sqlite3_exec(db, "CREATE TABLE people (id TEXT PRIMARY KEY, name TEXT, city TEXT); CREATE INDEX by_city ON people (city)", 0, 0, 0), 0);
Ok(Sq.sqlite3_prepare_v2(db, "INSERT INTO people VALUES (?, ?, ?)", -1, out var add, 0), 0);
for (int n = 0; n < 1000; n++)
{
    Ok(Sq.sqlite3_bind_text(add, 1, Guid.NewGuid().ToString(), -1, -1), 0); Ok(Sq.sqlite3_bind_text(add, 2, $"Person {n} <b>", -1, -1), 0); Ok(Sq.sqlite3_bind_text(add, 3, $"city{n % 50}", -1, -1), 0);
    Ok(Sq.sqlite3_step(add), 101); Sq.sqlite3_reset(add);
}
Ok(Sq.sqlite3_prepare_v2(db, "SELECT id, name, city FROM people WHERE city = ? LIMIT 20", -1, out var find, 0), 0);
var gate = new object();
var app = WebApplication.CreateSlimBuilder(args).Build();
app.MapGet("/hello", () => Results.Content("<p>hello</p>", "text/html; charset=utf-8"));
app.MapGet("/people/{city}", (string city) =>
{
    var page = new StringBuilder($"<h1>{WebUtility.HtmlEncode(city)}</h1><ul>");
    lock (gate)
    {
        Ok(Sq.sqlite3_bind_text(find, 1, city, -1, -1), 0);
        while (Sq.sqlite3_step(find) == 100) page.Append($"<li><a href=\"/person/{WebUtility.HtmlEncode(Sq.Text(find, 0))}\">{WebUtility.HtmlEncode(Sq.Text(find, 1))}</a> {WebUtility.HtmlEncode(Sq.Text(find, 2))}</li>");
        Sq.sqlite3_reset(find);
    }
    return Results.Content(page.Append("</ul>").ToString(), "text/html; charset=utf-8");
});
app.Run("http://127.0.0.1:18084");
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
    [DllImport(L)] public static extern nint sqlite3_column_text(nint s, int i);
    public static string Text(nint s, int i) => Marshal.PtrToStringUTF8(sqlite3_column_text(s, i)) ?? "";
}
