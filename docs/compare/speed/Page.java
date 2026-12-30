class Page {
    static String escape(String s) {
        var r = new StringBuilder();
        for (char c : s.toCharArray()) switch (c) {
            case '<' -> r.append("&lt;");
            case '>' -> r.append("&gt;");
            case '&' -> r.append("&amp;");
            case '"' -> r.append("&quot;");
            case '\'' -> r.append("&#x27;");
            default -> r.append(c);
        }
        return r.toString();
    }
    static String build(int rows) {
        var page = new StringBuilder("<ul>");
        for (int n = 0; n < rows; n++) {
            String name = escape("Person " + n + " <b>");
            page.append("<li title=\"").append(name).append("\">").append(name).append(": ").append(n).append("</li>");
        }
        return page.append("</ul>").toString();
    }
    public static void main(String[] a) {
        for (int i = 0; i < 199; i++) build(1000);
        System.out.println(build(1000));
    }
}
