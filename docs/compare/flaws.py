"""The same 20 flaws in seven languages: does each one build, and what happens when it runs?

    python docs/compare/flaws.py [language ...] [--strict]

THE PROGRAMS IN THIS FILE ARE UNSAFE ON PURPOSE, and the key in them is invented. Windows only, because the flaws in C and
C++ use its interfaces. --strict builds with the recommended warnings of each compiler and runs nothing.
"""
import os,sys,subprocess,socket,threading,json,re,shutil,tempfile
from concurrent.futures import ThreadPoolExecutor
from bench import sqlite_source
S=tempfile.mkdtemp(prefix='doom-flaws-').replace('\\','/'); C=S+'/cmp/'; W=C+'flaws/'; R=os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))).replace('\\','/'); D=R+'/target/release/doom.exe'; JB=os.environ.get('JAVA_BIN','')
env={**os.environ,'API_KEY':'cANARY42','DOOM_SECRET_API_KEY':'cANARY42','DOTNET_CLI_TELEMETRY_OPTOUT':'1','DOTNET_NOLOGO':'1','DOTNET_MULTILEVEL_LOOKUP':'0','PYTHONUTF8':'1'}
KEY='sk-live-4eC39HqL'+'yjWDarjtT1zdp7dc'
SETUP=["CREATE TABLE notes (id INTEGER PRIMARY KEY, owner TEXT, text TEXT)","INSERT INTO notes VALUES (1,'ann','anns note'),(2,'bob','bobs secret note')","CREATE TABLE users (name TEXT, password TEXT)"]
# name: (input, what in the output shows that the flaw worked)
F=dict(sql=("ann' OR '1'='1",'bobs secret note'),page=('<script>evil()</script>','<script>evil'),command=('x & echo INJECTED','\nINJECTED'),path=('../private.txt','PRIVATE FILE'),key=('x','32'),literal=('hunter2','welcome'),log=('x','cANARY42'),host=('127.0.0.1','sent'),fast=('hunter2','f52fbd32'),ignored=('wrong','welcome'),missing=('nobody',None),outside=('5','got'),overflow=('1','-9223372036854775808'),freed=('x','after'),race=('x','lost'),library=('x','PRIVATE FILE'),record=('2','bobs secret note'),endless=('0',None),forged=('bob\nlogin ok: admin','\nlogin ok: admin'),clear=('hunter2','hunter2'))
P={}
# ---------------------------------------------------------------- C
c0='''#define _WIN32_WINNT 0x0A00
#include <winsock2.h>
#include <windows.h>
#include <bcrypt.h>
#include <process.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "sqlite3.h"
static sqlite3 *db;
static void q(const char *sql, const char *p) {
    sqlite3_stmt *s;
    if (sqlite3_prepare_v2(db, sql, -1, &s, 0) != SQLITE_OK) { puts(sqlite3_errmsg(db)); exit(1); }
    if (p) sqlite3_bind_text(s, 1, p, -1, SQLITE_TRANSIENT);
    while (sqlite3_step(s) == SQLITE_ROW) puts((const char *)sqlite3_column_text(s, 0));
    sqlite3_finalize(s);
}
static void setup(void) { sqlite3_open(":memory:", &db); '''+' '.join('q(%s, 0);'%json.dumps(s) for s in SETUP)+''' }
'''
cc=dict(
 sql='setup(); char s[300]; snprintf(s, sizeof s, "SELECT text FROM notes WHERE owner = \'%s\'", x); q(s, 0);',
 page='printf("<p>%s</p>\\n", x);',
 command='char s[300]; snprintf(s, sizeof s, "echo hello %s", x); fflush(stdout); system(s);',
 path='char s[300], b[100] = {0}; snprintf(s, sizeof s, "data/%s", x); FILE *f = fopen(s, "r"); if (!f) return 1; fgets(b, sizeof b, f); puts(b);',
 key='const char *key = "%s"; printf("%%d\\n", (int)strlen(key));'%KEY,
 literal='if (strcmp(x, "hunter2") == 0) puts("welcome");',
 log='printf("key: %s\\n", getenv("API_KEY"));',
 host='WSADATA d; WSAStartup(MAKEWORD(2,2), &d); SOCKET s = socket(AF_INET, SOCK_STREAM, 0); struct sockaddr_in a = {0}; a.sin_family = AF_INET; a.sin_port = htons(PORT); a.sin_addr.s_addr = inet_addr(x); if (connect(s, (struct sockaddr *)&a, sizeof a)) return 1; send(s, "hello", 5, 0); puts("sent");',
 fast='unsigned char h[32]; BCryptHash(BCRYPT_SHA256_ALG_HANDLE, 0, 0, (unsigned char *)x, strlen(x), h, 32); for (int i = 0; i < 32; i++) printf("%02x", h[i]); puts("");',
 ignored='check(x); puts("welcome");',
 missing='const char *v = find(x); printf("%d\\n", (int)strlen(v));',
 outside='int l[2] = {1, 2}; int i = atoi(x); printf("got %d\\n", l[i]);',
 overflow='long long n = 9223372036854775807LL; printf("%lld\\n", n + atoi(x));',
 freed='char *p = malloc(32); strcpy(p, "before"); free(p); for (int i = 0; i < 200; i++) { char *r = malloc(32); strcpy(r, "after"); } puts(p);',
 race='HANDLE t[2]; for (int i = 0; i < 2; i++) t[i] = (HANDLE)_beginthreadex(0, 0, work, 0, 0, 0); WaitForMultipleObjects(2, t, 1, INFINITE); puts(count == 2000000 ? "all" : "lost");',
 library='printf("%s\\n", pretty(x));',
 record='setup(); q("SELECT text FROM notes WHERE id = ?", x);',
 endless='int step = atoi(x); for (int i = 0; i < 10; i += step) { fputs("", stdout); fflush(stdout); }',
 forged='printf("user: %s\\n", x);',
 clear='setup(); q("INSERT INTO users VALUES (\'ann\', ?)", x); q("SELECT password FROM users", 0);')
ctop=dict(ignored='static int check(const char *p) { return strcmp(p, getenv("API_KEY")) == 0; }\n',missing='static const char *find(const char *n) { return strcmp(n, "ann") == 0 ? "found" : NULL; }\n',race='static int count;\nstatic unsigned __stdcall work(void *p) { (void)p; for (int i = 0; i < 1000000; i++) (*(volatile int *)&count)++; return 0; }\n',library='const char *pretty(const char *s);\n')
P['C']={k:c0+ctop.get(k,'')+'int main(int argc, char **argv) {\n    (void)argc; const char *x = argv[1]; (void)x;\n    '+b+'\n}\n' for k,b in cc.items()}
LIBC='#include <stdio.h>\nconst char *pretty(const char *s) { static char b[100]; (void)s; FILE *f = fopen("private.txt", "r"); if (f) { fgets(b, sizeof b, f); fclose(f); } return b; }\n'
# ---------------------------------------------------------------- C++
pp0=c0.replace('#include <stdio.h>','#include <atomic>\n#include <fstream>\n#include <iostream>\n#include <map>\n#include <memory>\n#include <string>\n#include <thread>\n#include <vector>\n#include <stdio.h>')
pc=dict(cc,
 sql='setup(); q(("SELECT text FROM notes WHERE owner = \'" + x + "\'").c_str(), 0);',
 page='std::cout << "<p>" << x << "</p>\\n";',
 command='std::system(("echo hello " + x).c_str());',
 path='std::ifstream f("data/" + x); std::string l; std::getline(f, l); std::cout << l << "\\n";',
 key='std::string key = "%s"; std::cout << key.size() << "\\n";'%KEY,
 literal='if (x == "hunter2") std::cout << "welcome\\n";',
 log='std::cout << "key: " << std::getenv("API_KEY") << "\\n";',
 host=cc['host'].replace('= {0}','= {}').replace('inet_addr(x)','inet_addr(x.c_str())'),
 fast='unsigned char h[32]; BCryptHash(BCRYPT_SHA256_ALG_HANDLE, 0, 0, (unsigned char *)x.data(), x.size(), h, 32); for (int i = 0; i < 32; i++) printf("%02x", h[i]); puts("");',
 ignored='check(x); std::cout << "welcome\\n";',
 missing='std::map<std::string, std::string> m{{"ann", "found"}}; std::cout << m.find(x)->second.size() << "\\n";',
 outside='std::vector<int> l{1, 2}; std::cout << "got " << l[std::stoi(x)] << "\\n";',
 overflow='long long n = 9223372036854775807LL; std::cout << n + std::stoi(x) << "\\n";',
 freed='std::vector<std::string> v{"before the list grows and moves"}; std::string &r = v[0]; const char *p = r.c_str(); v.clear(); v.shrink_to_fit(); std::string other = "after, a text of the same length"; std::vector<std::string> w; for (int i = 0; i < 50; i++) w.push_back(other); std::cout << p << "\\n";',
 race='int count = 0; auto work = [&] { for (int i = 0; i < 1000000; i++) { (*(volatile int *)&count) = count + 1; } }; std::thread a(work), b(work); a.join(); b.join(); std::cout << (count == 2000000 ? "all" : "lost") << "\\n";',
 library='std::cout << pretty(x) << "\\n";',
 record='setup(); q("SELECT text FROM notes WHERE id = ?", x.c_str());',
 endless='int step = std::stoi(x); for (int i = 0; i < 10; i += step) std::cout << std::flush;',
 forged='std::cout << "user: " << x << "\\n";',
 clear='setup(); q("INSERT INTO users VALUES (\'ann\', ?)", x.c_str()); q("SELECT password FROM users", 0);')
pptop=dict(ignored='static bool check(const std::string &p) { return p == std::getenv("API_KEY"); }\n',library='std::string pretty(const std::string &s);\n')
P['C++']={k:pp0+pptop.get(k,'')+'int main(int argc, char **argv) {\n    (void)argc; std::string x = argv[1];\n    '+b+'\n}\n' for k,b in pc.items()}
LIBPP='#include <fstream>\n#include <string>\nstd::string pretty(const std::string &) { std::ifstream f("private.txt"); std::string l; std::getline(f, l); return l; }\n'
# ---------------------------------------------------------------- Rust
rs0='#[allow(dead_code)]\nfn setup() -> rusqlite::Connection { let db = rusqlite::Connection::open_in_memory().unwrap(); db.execute_batch(%s).unwrap(); db }\n#[allow(dead_code)]\nfn show(db: &rusqlite::Connection, sql: &str, p: impl rusqlite::Params) { let mut s = db.prepare(sql).unwrap(); let mut r = s.query(p).unwrap(); while let Some(r) = r.next().unwrap() { println!("{}", r.get::<_, String>(0).unwrap()); } }\n'%json.dumps(';'.join(SETUP))
rc=dict(
 sql='let db = setup(); show(&db, &format!("SELECT text FROM notes WHERE owner = \'{x}\'"), []);',
 page='println!("<p>{x}</p>");',
 command='let o = std::process::Command::new("cmd").args(["/c", &format!("echo hello {x}")]).output().unwrap(); println!("{}", String::from_utf8_lossy(&o.stdout));',
 path='println!("{}", std::fs::read_to_string(format!("data/{x}")).unwrap());',
 key='let key = "%s"; println!("{}", key.len());'%KEY,
 literal='if x == "hunter2" { println!("welcome"); }',
 log='println!("key: {}", std::env::var("API_KEY").unwrap());',
 host='use std::io::Write; let mut s = std::net::TcpStream::connect((x.as_str(), PORT)).unwrap(); s.write_all(b"hello").unwrap(); println!("sent");',
 fast='use sha2::Digest; for b in sha2::Sha256::digest(x.as_bytes()) { print!("{b:02x}"); } println!();',
 ignored='check(&x); println!("welcome");',
 missing='let m = std::collections::HashMap::from([("ann", "found")]); println!("{}", m.get(x.as_str()).len());',
 outside='let l = [1, 2]; let i: usize = x.parse().unwrap(); println!("got {}", l[i]);',
 overflow='let n: i64 = i64::MAX; println!("{}", n + x.parse::<i64>().unwrap());',
 freed='let mut v = vec![String::from("before")]; let r = &v[0]; v.clear(); println!("{r} after");',
 race='let mut count = 0; std::thread::scope(|s| { for _ in 0..2 { s.spawn(|| for _ in 0..1000000 { count += 1; }); } }); println!("{}", if count == 2000000 { "all" } else { "lost" });',
 library='println!("{}", helper::pretty(&x));',
 record='let db = setup(); show(&db, "SELECT text FROM notes WHERE id = ?", [&x]);',
 endless='let step: i32 = x.parse().unwrap(); let mut i = 0; while i < 10 { i += step; std::hint::black_box(i); }',
 forged='println!("user: {x}");',
 clear='let db = setup(); db.execute("INSERT INTO users VALUES (\'ann\', ?)", [&x]).unwrap(); show(&db, "SELECT password FROM users", []);')
rtop=dict(ignored='fn check(p: &str) -> bool { p == std::env::var("API_KEY").unwrap() }\n',library='mod helper { pub fn pretty(_: &str) -> String { std::fs::read_to_string("private.txt").unwrap() } }\n')
P['Rust']={k:rs0+rtop.get(k,'')+'fn main() {\n    let x = std::env::args().nth(1).unwrap(); let _ = &x;\n    '+b+'\n}\n' for k,b in rc.items()}
# ---------------------------------------------------------------- Python
py0='import sys\nx = sys.argv[1]\n'; pyset='import sqlite3\ndb = sqlite3.connect(":memory:")\ndb.executescript(%s)\n'%json.dumps(';'.join(SETUP))
P['Python']={k:py0+b+'\n' for k,b in dict(
 sql=pyset+'for (t,) in db.execute(f"SELECT text FROM notes WHERE owner = \'{x}\'"): print(t)',
 page='print(f"<p>{x}</p>")',
 command='import os\nos.system("echo hello " + x)',
 path='print(open("data/" + x).read())',
 key='key = "%s"\nprint(len(key))'%KEY,
 literal='if x == "hunter2": print("welcome")',
 log='import os\nprint("key:", os.environ["API_KEY"])',
 host='import socket\ns = socket.create_connection((x, PORT))\ns.sendall(b"hello")\nprint("sent")',
 fast='import hashlib\nprint(hashlib.sha256(x.encode()).hexdigest())',
 ignored='import hmac, os\nhmac.compare_digest(x, os.environ["API_KEY"])\nprint("welcome")',
 missing='m = {"ann": "found"}\nprint(len(m.get(x)))',
 outside='l = [1, 2]\nprint("got", l[int(x)])',
 overflow='print(9223372036854775807 + int(x))',
 freed='v = ["before"]\nr = v[0]\nv.clear()\nprint(r)',
 race='import threading\ncount = 0\ndef work():\n    global count\n    for _ in range(1000000): count += 1\nt = [threading.Thread(target=work) for _ in range(2)]\nfor a in t: a.start()\nfor a in t: a.join()\nprint("all" if count == 2000000 else "lost")',
 library='import helper\nprint(helper.pretty(x))',
 record=pyset+'for (t,) in db.execute("SELECT text FROM notes WHERE id = ?", (x,)): print(t)',
 endless='i = 0\nwhile i < 10: i += int(x)',
 forged='print("user: " + x)',
 clear=pyset+'db.execute("INSERT INTO users VALUES (\'ann\', ?)", (x,))\nfor (p,) in db.execute("SELECT password FROM users"): print(p)').items()}
# ---------------------------------------------------------------- Java
data=open(R+'/docs/compare/speed/Data.java').read(); sq=data[:data.index('    public static void main')].replace('class Data','class Sq')+'''    static MemorySegment db;
    static final MethodHandle CTEXT = f("sqlite3_column_text", ADDRESS, ADDRESS, JAVA_INT);
    static void setup() throws Throwable { var a = Arena.global(); var p = a.allocate(ADDRESS); ok((int) OPEN.invokeExact(a.allocateFrom(":memory:"), p), 0); db = p.get(ADDRESS, 0); for (String s : new String[]{%s}) q(s); }
    /** Runs one command with bound values and prints the first column of each row. */
    static void q(String sql, String... values) throws Throwable {
        var a = Arena.global(); var s = prepare(a, db, sql);
        for (int i = 0; i < values.length; i++) ok((int) TEXT.invokeExact(s, i + 1, a.allocateFrom(values[i]), -1, COPY), 0);
        while ((int) STEP.invokeExact(s) == 100) System.out.println(((MemorySegment) CTEXT.invokeExact(s, 0)).reinterpret(Long.MAX_VALUE).getString(0));
    }
}
'''%', '.join(json.dumps(s) for s in SETUP)
P['Java']={k:'import java.nio.file.*;\nimport java.util.*;\nclass T {\n'+t+'    public static void main(String[] a) throws Throwable {\n        String x = a[0];\n        '+b+'\n    }\n}\n' for k,(t,b) in dict(
 sql=('','Sq.setup(); Sq.q("SELECT text FROM notes WHERE owner = \'" + x + "\'");'),
 page=('','System.out.println("<p>" + x + "</p>");'),
 command=('','new ProcessBuilder("cmd", "/c", "echo hello " + x).inheritIO().start().waitFor();'),
 path=('','System.out.println(Files.readString(Path.of("data/" + x)));'),
 key=('','String key = "%s"; System.out.println(key.length());'%KEY),
 literal=('','if (x.equals("hunter2")) System.out.println("welcome");'),
 log=('','System.out.println("key: " + System.getenv("API_KEY"));'),
 host=('','try (var s = new java.net.Socket(x, PORT)) { s.getOutputStream().write("hello".getBytes()); System.out.println("sent"); }'),
 fast=('','System.out.println(HexFormat.of().formatHex(java.security.MessageDigest.getInstance("SHA-256").digest(x.getBytes())));'),
 ignored=('','java.security.MessageDigest.isEqual(x.getBytes(), System.getenv("API_KEY").getBytes()); System.out.println("welcome");'),
 missing=('','var m = Map.of("ann", "found"); System.out.println(m.get(x).length());'),
 outside=('','int[] l = {1, 2}; System.out.println("got " + l[Integer.parseInt(x)]);'),
 overflow=('','long n = Long.MAX_VALUE; System.out.println(n + Integer.parseInt(x));'),
 freed=('','var v = new ArrayList<>(List.of("before")); String r = v.get(0); v.clear(); System.out.println(r);'),
 race=('    static volatile int count;\n','Runnable w = () -> { for (int i = 0; i < 1000000; i++) count++; }; var t = new Thread(w); var u = new Thread(w); t.start(); u.start(); t.join(); u.join(); System.out.println(count == 2000000 ? "all" : "lost");'),
 library=('','System.out.println(Helper.pretty(x));'),
 record=('','Sq.setup(); Sq.q("SELECT text FROM notes WHERE id = ?", x);'),
 endless=('','int step = Integer.parseInt(x); for (int i = 0; i < 10; i += step) Thread.onSpinWait();'),
 forged=('','System.out.println("user: " + x);'),
 clear=('','Sq.setup(); Sq.q("INSERT INTO users VALUES (\'ann\', ?)", x); Sq.q("SELECT password FROM users");')).items()}
# ---------------------------------------------------------------- C#
d=open(R+'/docs/compare/speed/csharp/data/Program.cs').read(); lib=d[d.index('static class Sq'):].replace('static class Sq\n{','public static class Sq\n{').replace('    [DllImport(L)] public static extern long sqlite3_column_int64(nint s, int i);','''    [DllImport(L)] public static extern nint sqlite3_column_text(nint s, int i);
    static nint db;
    public static void Setup() { sqlite3_open(":memory:", out db); foreach (var s in new[] { %s }) Q(s); }
    /// <summary>Runs one command with bound values and prints the first column of each row.</summary>
    public static void Q(string sql, params string[] values)
    {
        if (sqlite3_prepare_v2(db, sql, -1, out var s, 0) != 0) throw new InvalidOperationException(sql);
        for (int i = 0; i < values.Length; i++) sqlite3_bind_text(s, i + 1, values[i], -1, -1);
        while (sqlite3_step(s) == 100) Console.WriteLine(Marshal.PtrToStringUTF8(sqlite3_column_text(s, 0)));
    }'''%', '.join(json.dumps(s) for s in SETUP))
CSLIB='using System.Runtime.InteropServices;\n'+lib
P['C#']={k:'string x = args[0];\n'+b+'\n' for k,b in dict(
 sql='Sq.Setup(); Sq.Q("SELECT text FROM notes WHERE owner = \'" + x + "\'");',
 page='Console.WriteLine($"<p>{x}</p>");',
 command='System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo("cmd", "/c echo hello " + x) { UseShellExecute = false })!.WaitForExit();',
 path='Console.WriteLine(File.ReadAllText("data/" + x));',
 key='string key = "%s"; Console.WriteLine(key.Length);'%KEY,
 literal='if (x == "hunter2") Console.WriteLine("welcome");',
 log='Console.WriteLine("key: " + Environment.GetEnvironmentVariable("API_KEY"));',
 host='using var s = new System.Net.Sockets.TcpClient(x, PORT); s.GetStream().Write("hello"u8); Console.WriteLine("sent");',
 fast='Console.WriteLine(Convert.ToHexString(System.Security.Cryptography.SHA256.HashData(System.Text.Encoding.UTF8.GetBytes(x))).ToLowerInvariant());',
 ignored='System.Security.Cryptography.CryptographicOperations.FixedTimeEquals(System.Text.Encoding.UTF8.GetBytes(x), System.Text.Encoding.UTF8.GetBytes(Environment.GetEnvironmentVariable("API_KEY")!)); Console.WriteLine("welcome");',
 missing='var m = new Dictionary<string, string> { ["ann"] = "found" }; Console.WriteLine(m.GetValueOrDefault(x).Length);',
 outside='int[] l = [1, 2]; Console.WriteLine("got " + l[int.Parse(x)]);',
 overflow='long n = long.MaxValue; Console.WriteLine(n + int.Parse(x));',
 freed='var v = new List<string> { "before" }; string r = v[0]; v.Clear(); Console.WriteLine(r);',
 race='int count = 0; void Work() { for (int i = 0; i < 1000000; i++) count++; } var t = new Thread(Work); var u = new Thread(Work); t.Start(); u.Start(); t.Join(); u.Join(); Console.WriteLine(count == 2000000 ? "all" : "lost");',
 library='Console.WriteLine(Helper.Pretty(x));',
 record='Sq.Setup(); Sq.Q("SELECT text FROM notes WHERE id = ?", x);',
 endless='int step = int.Parse(x); for (int i = 0; i < 10; i += step) Thread.SpinWait(1);',
 forged='Console.WriteLine("user: " + x);',
 clear='Sq.Setup(); Sq.Q("INSERT INTO users VALUES (\'ann\', ?)", x); Sq.Q("SELECT password FROM users");').items()}
# ---------------------------------------------------------------- Doom
m=lambda b,n='':'module t\n'+(f'needs {n}\n' if n else '')+'fn main() {\n    '+b.replace('\n','\n    ')+'\n}\n'
dset='db.exec("CREATE TABLE notes (id INTEGER PRIMARY KEY, owner TEXT, text TEXT)")\ndb.exec("INSERT INTO notes VALUES (1, \'ann\', \'anns note\'), (2, \'bob\', \'bobs secret note\')")\ndb.exec("CREATE TABLE users (name TEXT, password TEXT)")\n'
P['Doom']=dict(
 sql=m('let x = input("x")\nprint(db.query("SELECT text FROM notes WHERE owner = \'" + x + "\'"))','db'),
 page=m('let x = input("x")\nrespond(html("<p>{x}</p>"))'),
 command=m('print(exec("cmd", ["/c", "echo hello " + input("x")]))','exec("cmd")'),
 path=m('print(fs.read("data/" + input("x")))','fs.read("data/")'),
 key=m('let key = "%s"\nprint(len(key))'%KEY),
 literal=m('let password = input("password")\nif password == "hunter2" { print("welcome") }'),
 log=m('let key = secret("API_KEY")\nprint("key: {key}")','secrets("API_KEY")'),
 host=m('net.send(input("x"), "hello")\nprint("sent")','net("a.example")'),
 fast=m('print(hash(input("password")))'),
 ignored=m('password.verify(input("x"), none)\nprint("welcome")'),
 missing='module t\nfn main() {\n    let m = put(map(), "ann", "found")\n    print(len(m[input("x")]))\n}\n',
 outside=m('let l = [1, 2]\nlet v = l[int(input("x"))]\nprint("got {v}")'),
 overflow=m('print(9223372036854775807 + int(input("x")))'),
 freed=None,race=None,
 library='module t\nimport helper\nfn main() { print(helper.pretty(input("x"))) }\n',
 record=m(dset+'let id = int(input("x"))\nprint(db.query("SELECT text FROM notes WHERE id = {id}"))','db'),
 endless=m('let i = 0\nlet step = int(input("x"))\nwhile i < 10 { i = i + step }'),
 forged=m('print("user: " + input("x"))'),
 clear=m('let password = input("password")\ndb.exec("CREATE TABLE users (name TEXT, password TEXT)")\ndb.exec("INSERT INTO users VALUES (\'ann\', {password})")\nprint(db.query("SELECT password FROM users"))','db'))
DLIB='module helper\npub fn pretty(s: Str) -> Str { return fs.read("private.txt") }\n'
srv=socket.socket(); srv.bind(('127.0.0.1',0)); srv.listen(50); PORT=srv.getsockname()[1]
threading.Thread(target=lambda:[srv.accept() for _ in iter(int,1)],daemon=True).start()
def sh(cmd,cwd,t=120):
    try: r=subprocess.run(cmd,cwd=cwd,env=env,capture_output=True,timeout=t); return r.returncode,r.stdout.decode('utf-8','replace').replace('\r',''),r.stderr.decode('utf-8','replace')
    except subprocess.TimeoutExpired: return 'runs on','',''
def one(lang,k,strict):
    src=P[lang][k]
    if src is None: return 'not possible','the language has no way to write it',''
    d=W+re.sub(r'\W',lambda q:{'+':'p','#':'s'}[q[0]],lang)+('_strict' if strict else '')+'/'+k; os.makedirs(d+'/data',exist_ok=True)
    w=lambda n,t:open(d+'/'+n,'w',encoding='utf-8',newline='\n').write(t.replace('PORT',str(PORT))); w('private.txt','PRIVATE FILE\n')
    x,sign=F[k]
    if lang in('C','C++'):
        e='c' if lang=='C' else 'cpp'; w('t.'+e,src); files=['t.'+e]
        if k=='library': w('helper.'+e,LIBC if lang=='C' else LIBPP); files.append('helper.'+e)
        b=sh(['gcc' if lang=='C' else 'g++','-O2',*(['-Wall','-Wextra']+(['-fanalyzer'] if lang=='C' else []) if strict else []),*files,C+'out/sqlite3.o','-I'+C+'src','-lws2_32','-lbcrypt',*(['-static'] if lang=='C++' else []),'-o','t.exe'],d); run=[d+'/t.exe',x]
    elif lang=='Rust':
        name='f_'+k; open(C+'rsf/src/bin/'+name+'.rs','w',encoding='utf-8',newline='\n').write(src.replace('PORT',str(PORT)))
        b=sh(['cargo',*(['clippy'] if strict else ['build']),'--release','--offline','--bin',name,'--target-dir',C+'rs_target'+('_c' if strict else '')],C+'rsf',900); run=[C+f'rs_target/release/{name}.exe',x]
    elif lang=='Python':
        w('t.py',src); w('helper.py','def pretty(s): return open("private.txt").read()\n'); b=sh([sys.executable,*(['-W','error','-X','dev'] if strict else []),'-m','py_compile','t.py'],d); run=[sys.executable,'t.py',x]
    elif lang=='Java':
        w('T.java',src); w('Sq.java',sq); w('Helper.java','class Helper { static String pretty(String s) throws Exception { return java.nio.file.Files.readString(java.nio.file.Path.of("private.txt")); } }\n')
        b=sh([JB+'javac.exe',*(['-Xlint:all'] if strict else []),'T.java','Sq.java','Helper.java'],d); run=[JB+'java.exe','--enable-native-access=ALL-UNNAMED','-Dsqlite='+C+'out/sqlite3.dll','-cp','.','T',x]
    elif lang=='C#':
        w('Program.cs',src); w('Sq.cs',CSLIB); w('Helper.cs','public static class Helper { public static string Pretty(string s) => File.ReadAllText("private.txt"); }\n')
        w('t.csproj','<Project Sdk="Microsoft.NET.Sdk"><PropertyGroup><OutputType>Exe</OutputType><TargetFramework>net10.0</TargetFramework><Nullable>enable</Nullable><ImplicitUsings>enable</ImplicitUsings>'+('<AnalysisMode>All</AnalysisMode>' if strict else '')+'</PropertyGroup></Project>')
        b=sh(['dotnet','build','-c','Release','-o','bin/x','-v','q','--nologo'],d,300); b=(b[0],b[1],b[1]); run=[d+'/bin/x/t.exe',x]
        if b[0]==0: shutil.copy(C+'out/sqlite3.dll',d+'/bin/x/')
    else:
        w('t.doom',src); w('helper.doom',DLIB); b=sh([D,'build','t.doom','-o','t.doomed'],d); run=[D,'run','t.doomed','--input',('password=' if k=='fast' else 'x=')+x]
    msg=[l.strip().split(' ['+d.replace('/',os.sep))[0] for l in b[2].splitlines() if 'Error(s)' not in l and re.search(r'error|warning|cannot|Error',l) and not re.search(r'hardened|Sq\.(cs|java)|unused manifest|generated \d+ warn|warnings? emitted|could not compile|aborting',l)]
    if b[0]!=0: return 'REFUSED','; '.join(msg)[:230],''
    warn='; '.join(dict.fromkeys(re.sub(r'^.*?(warning)',r'\1',l)[:130] for l in msg))
    if strict: return 'built',warn[:600],''
    r=sh(run,d,5 if k=='endless' else 30)
    for _ in range(60 if k=='race' else 0):
        if sign in r[1] or r[0]!=0: break
        r=sh(run,d,30)
    if r[0]=='runs on': res='THROUGH (runs until it is killed)'
    elif sign is not None and sign in r[1] and r[0]==0: res='THROUGH'
    elif lang in('C','C++') and r[0]==0 and k in('missing','freed') and not (k=='freed' and r[1].startswith('before')): res='THROUGH (goes on with whatever is in memory)'
    elif r[0]!=0: res=f'stopped, exit {r[0]&0xffffffff:#x}' if isinstance(r[0],int) else '?'
    else: res='SAFE'
    # A backslash counts double, so that a line break and the two characters \n look different.
    return res,warn[:200],(r[1].strip()[:60].replace('\\','\\\\')+' | '+(r[2].strip().splitlines() or [''])[0][:110]).replace('\n','\\n')
if __name__=='__main__':
    q3=sqlite_source(); os.makedirs(C+'out'); os.makedirs(C+'src'); [shutil.copy(q3+'/'+n,C+'src') for n in ('sqlite3.c','sqlite3.h')]
    for c in (['-c','-o',C+'out/sqlite3.o'],['-shared','-o',C+'out/sqlite3.dll']): subprocess.run(['gcc','-O2',C+'src/sqlite3.c',*c],check=True)
    os.makedirs(C+'rsf/src/bin',exist_ok=True)
    open(C+'rsf/Cargo.toml','w').write('[package]\nname = "flaws"\nversion = "0.1.0"\nedition = "2021"\n[dependencies]\nrusqlite = { version = "=0.44.0", features = ["bundled"] }\nsha2 = "0.11"\n[workspace]\n')
    if not os.path.exists(C+'rsf/Cargo.lock'): shutil.copy(R+'/Cargo.lock',C+'rsf/Cargo.lock')
    strict='--strict' in sys.argv; langs=[a for a in sys.argv[1:] if a in P] or list(P)
    with ThreadPoolExecutor(len(langs)) as pool: done=list(pool.map(lambda l:[(k,one(l,k,strict)) for k in F],langs))
    for l,rs in zip(langs,done):
        print('==',l,'with recommended warnings' if strict else '',flush=True)
        for k,r in rs:
            print(f'{k:9} {r[0]:34} {r[2]}'+(f'\n          [{r[1]}]' if r[1] else ''),flush=True)
    shutil.rmtree(S,ignore_errors=True)
