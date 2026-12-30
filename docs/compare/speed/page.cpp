#include <iostream>
#include <string>
static std::string escape(const std::string &s) {
    std::string r;
    for (char c : s) switch (c) {
        case '<': r += "&lt;"; break;
        case '>': r += "&gt;"; break;
        case '&': r += "&amp;"; break;
        case '"': r += "&quot;"; break;
        case '\'': r += "&#x27;"; break;
        default: r += c;
    }
    return r;
}
static std::string build(int rows) {
    std::string page = "<ul>";
    for (int n = 0; n < rows; n++) {
        std::string name = escape("Person " + std::to_string(n) + " <b>");
        page += "<li title=\"" + name + "\">" + name + ": " + std::to_string(n) + "</li>";
    }
    return page + "</ul>";
}
int main() {
    size_t all = 0;
    for (int i = 0; i < 199; i++) all += build(1000).size();
    std::cout << build(1000) << "\n";
    return all == 0;
}
