#include <stdio.h>
#include <stdlib.h>
#include <string.h>
typedef struct { char *text; size_t len, room; } Text;
static void add(Text *t, const char *s, size_t n) {
    if (t->len + n + 1 > t->room) {
        t->room = (t->len + n + 1) * 2;
        t->text = realloc(t->text, t->room);
        if (!t->text) exit(1);
    }
    memcpy(t->text + t->len, s, n); t->len += n; t->text[t->len] = 0;
}
static void put(Text *t, const char *s) { add(t, s, strlen(s)); }
static void escape(Text *t, const char *s) {
    for (; *s; s++) switch (*s) {
        case '<': put(t, "&lt;"); break;
        case '>': put(t, "&gt;"); break;
        case '&': put(t, "&amp;"); break;
        case '"': put(t, "&quot;"); break;
        case '\'': put(t, "&#x27;"); break;
        default: add(t, s, 1);
    }
}
static char *build(int rows) {
    Text t = {0}; char name[64], number[16];
    put(&t, "<ul>");
    for (int n = 0; n < rows; n++) {
        snprintf(name, sizeof name, "Person %d <b>", n); snprintf(number, sizeof number, "%d", n);
        put(&t, "<li title=\""); escape(&t, name); put(&t, "\">"); escape(&t, name); put(&t, ": "); put(&t, number); put(&t, "</li>");
    }
    put(&t, "</ul>");
    return t.text;
}
int main(void) {
    for (int i = 0; i < 199; i++) free(build(1000));
    char *p = build(1000); puts(p); free(p);
}
