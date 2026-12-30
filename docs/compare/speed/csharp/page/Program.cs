using System.Net;
using System.Text;
for (int i = 0; i < 199; i++) Build(1000);
Console.WriteLine(Build(1000));
static string Build(int rows)
{
    var page = new StringBuilder("<ul>");
    for (int n = 0; n < rows; n++)
    {
        string name = WebUtility.HtmlEncode($"Person {n} <b>");
        page.Append($"<li title=\"{name}\">{name}: {n}</li>");
    }
    return page.Append("</ul>").ToString();
}
