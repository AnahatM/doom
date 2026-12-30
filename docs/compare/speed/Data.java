import java.lang.foreign.*;
import java.lang.invoke.MethodHandle;
import static java.lang.foreign.ValueLayout.*;
/** The JDK has no database driver, so this calls SQLite directly. */
class Data {
    static final Linker L = Linker.nativeLinker();
    static final SymbolLookup LIB = SymbolLookup.libraryLookup(java.nio.file.Path.of(System.getProperty("sqlite")), Arena.global());
    static MethodHandle f(String name, MemoryLayout r, MemoryLayout... p) { return L.downcallHandle(LIB.find(name).orElseThrow(), FunctionDescriptor.of(r, p)); }
    static final MethodHandle OPEN = f("sqlite3_open", JAVA_INT, ADDRESS, ADDRESS), EXEC = f("sqlite3_exec", JAVA_INT, ADDRESS, ADDRESS, ADDRESS, ADDRESS, ADDRESS),
        PREPARE = f("sqlite3_prepare_v2", JAVA_INT, ADDRESS, ADDRESS, JAVA_INT, ADDRESS, ADDRESS), TEXT = f("sqlite3_bind_text", JAVA_INT, ADDRESS, JAVA_INT, ADDRESS, JAVA_INT, ADDRESS),
        INT = f("sqlite3_bind_int64", JAVA_INT, ADDRESS, JAVA_INT, JAVA_LONG), STEP = f("sqlite3_step", JAVA_INT, ADDRESS), RESET = f("sqlite3_reset", JAVA_INT, ADDRESS), COLUMN = f("sqlite3_column_int64", JAVA_LONG, ADDRESS, JAVA_INT);
    static final MemorySegment COPY = MemorySegment.ofAddress(-1), NONE = MemorySegment.NULL;
    static void ok(int r, int want) { if (r != want) throw new IllegalStateException("sqlite " + r); }
    static MemorySegment prepare(Arena a, MemorySegment db, String sql) throws Throwable {
        var p = a.allocate(ADDRESS); ok((int) PREPARE.invokeExact(db, a.allocateFrom(sql), -1, p, NONE), 0); return p.get(ADDRESS, 0);
    }
    public static void main(String[] args) throws Throwable {
        try (var a = Arena.ofConfined()) {
            var p = a.allocate(ADDRESS); ok((int) OPEN.invokeExact(a.allocateFrom(":memory:"), p), 0); var db = p.get(ADDRESS, 0);
            ok((int) EXEC.invokeExact(db, a.allocateFrom("CREATE TABLE people (name TEXT PRIMARY KEY, age INTEGER)"), NONE, NONE, NONE), 0);
            var in = prepare(a, db, "INSERT INTO people VALUES (?, ?)"); long sum = 0;
            for (int n = 0; n < 10000; n++) try (var b = Arena.ofConfined()) {
                ok((int) TEXT.invokeExact(in, 1, b.allocateFrom("person " + n), -1, COPY), 0); ok((int) INT.invokeExact(in, 2, (long) (n % 90)), 0);
                ok((int) STEP.invokeExact(in), 101); int r = (int) RESET.invokeExact(in);
            }
            var out = prepare(a, db, "SELECT age FROM people WHERE name = ?");
            for (int n = 0; n < 10000; n++) try (var b = Arena.ofConfined()) {
                ok((int) TEXT.invokeExact(out, 1, b.allocateFrom("person " + n), -1, COPY), 0);
                while ((int) STEP.invokeExact(out) == 100) sum += (long) COLUMN.invokeExact(out, 0);
                int r = (int) RESET.invokeExact(out);
            }
            System.out.println(sum);
        }
    }
}
