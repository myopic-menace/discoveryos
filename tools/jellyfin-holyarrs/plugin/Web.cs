using System.Net;
using System.Text;
using Microsoft.AspNetCore.Builder;
using Microsoft.AspNetCore.Hosting;
using Microsoft.AspNetCore.Http;
using Microsoft.AspNetCore.Http.Features;

namespace Jellyfin.Plugin.HolyArrsTab;

/// <summary>
/// Three things in front of Jellyfin's own pages, and nothing on disk is changed:
/// the tab's script is added to Jellyfin's page, the script is served, and
/// /holyarrs is passed on to HolyArrs on this computer. So HolyArrs itself never
/// has to be reachable from another device, and the tab works wherever Jellyfin does.
/// </summary>
public sealed class Web : IStartupFilter
{
    // HolyArrs is told the same path (HOLYARRS_URL_BASE), so nothing in it has to be rewritten.
    private const string Path = "/holyarrs";
    private const string Script = "/holyarrs-tab.js";
    private static readonly Uri Target = new("http://127.0.0.1:6262");

    // Headers about one connection, which are never passed on.
    private static readonly HashSet<string> Hop = new(StringComparer.OrdinalIgnoreCase)
    {
        "Connection", "Keep-Alive", "Proxy-Authenticate", "Proxy-Authorization", "Proxy-Connection", "TE", "Trailer", "Transfer-Encoding", "Upgrade",
    };

    // What a visitor must not be able to say about themselves: it is filled in here.
    private static readonly HashSet<string> Forwarding = new(StringComparer.OrdinalIgnoreCase)
    {
        "Forwarded", "X-Forwarded-For", "X-Forwarded-Host", "X-Forwarded-Proto", "X-Forwarded-Port", "X-Real-IP",
    };

    private static readonly HttpClient Http = new(new SocketsHttpHandler
    {
        AllowAutoRedirect = false,
        UseCookies = false,
        UseProxy = false,
        AutomaticDecompression = DecompressionMethods.None,
        ConnectTimeout = TimeSpan.FromSeconds(5),
        PooledConnectionIdleTimeout = TimeSpan.FromSeconds(30),
    })
    { Timeout = Timeout.InfiniteTimeSpan };

    private static readonly byte[] Js = Load();

    private static byte[] Load()
    {
        using var from = typeof(Web).Assembly.GetManifestResourceStream("tab.js")!;
        using var to = new MemoryStream();
        from.CopyTo(to);
        return to.ToArray();
    }

    public Action<IApplicationBuilder> Configure(Action<IApplicationBuilder> next) => app =>
    {
        app.Use(async (context, proceed) =>
        {
            var path = context.Request.Path;
            if (path.StartsWithSegments(Path))
            {
                await Pass(context);
            }
            else if (path == Script)
            {
                context.Response.ContentType = "text/javascript; charset=utf-8";
                context.Response.Headers.CacheControl = "no-cache";
                await context.Response.Body.WriteAsync(Js, context.RequestAborted);
            }
            else if (HttpMethods.IsGet(context.Request.Method) && IsPage(path.Value ?? ""))
            {
                await AddScript(context, proceed);
            }
            else
            {
                await proceed();
            }
        });
        next(app);
    };

    private static bool IsPage(string path)
        => path.EndsWith("/web/", StringComparison.OrdinalIgnoreCase) || path.EndsWith("/web/index.html", StringComparison.OrdinalIgnoreCase);

    private static async Task AddScript(HttpContext context, Func<Task> proceed)
    {
        // The whole page is needed, plain, and not "the same as last time".
        foreach (var h in new[] { "Accept-Encoding", "If-None-Match", "If-Modified-Since", "Range" })
        {
            context.Request.Headers.Remove(h);
        }

        var response = context.Response;
        var real = response.Body;
        using var page = new MemoryStream();
        response.Body = page;
        try
        {
            await proceed();
        }
        finally
        {
            response.Body = real;
        }

        var bytes = page.ToArray();
        if (!response.HasStarted && response.StatusCode == 200 && response.ContentType?.StartsWith("text/html", StringComparison.OrdinalIgnoreCase) == true)
        {
            var html = Encoding.UTF8.GetString(bytes);
            var end = html.LastIndexOf("</body>", StringComparison.OrdinalIgnoreCase);
            if (end >= 0)
            {
                bytes = Encoding.UTF8.GetBytes(html.Insert(end, $"<script defer src=\"{Script}\"></script>"));
                response.Headers.Remove("ETag");
                response.Headers.Remove("Last-Modified");
                response.Headers.CacheControl = "no-cache";
                response.ContentLength = bytes.Length;
            }
        }

        if (bytes.Length > 0)
        {
            await real.WriteAsync(bytes, context.RequestAborted);
        }
    }

    private static async Task Pass(HttpContext context)
    {
        var request = context.Request;
        if (context.Features.Get<IHttpMaxRequestBodySizeFeature>() is { IsReadOnly: false } size)
        {
            size.MaxRequestBodySize = null; // putting a HolyArrs backup back is a big upload
        }

        using var ask = new HttpRequestMessage(new HttpMethod(request.Method), new Uri(Target, request.Path.ToUriComponent() + request.QueryString.ToUriComponent()));
        if (request.ContentLength > 0 || request.Headers.ContainsKey("Transfer-Encoding"))
        {
            ask.Content = new StreamContent(request.Body);
        }

        foreach (var (name, values) in request.Headers)
        {
            if (!Hop.Contains(name) && !Forwarding.Contains(name) && !ask.Headers.TryAddWithoutValidation(name, (IEnumerable<string?>)values))
            {
                ask.Content?.Headers.TryAddWithoutValidation(name, (IEnumerable<string?>)values);
            }
        }

        ask.Headers.Host = request.Host.Value;
        var from = context.Connection.RemoteIpAddress;
        if (from is not null)
        {
            var address = (from.IsIPv4MappedToIPv6 ? from.MapToIPv4() : from).ToString();
            ask.Headers.TryAddWithoutValidation("X-Real-IP", address);
            ask.Headers.TryAddWithoutValidation("X-Forwarded-For", address);
        }

        ask.Headers.TryAddWithoutValidation("X-Forwarded-Proto", request.Scheme);

        HttpResponseMessage answer;
        try
        {
            answer = await Http.SendAsync(ask, HttpCompletionOption.ResponseHeadersRead, context.RequestAborted);
        }
        catch (HttpRequestException)
        {
            await NotRunning(context);
            return;
        }
        catch (OperationCanceledException) when (context.RequestAborted.IsCancellationRequested)
        {
            return;
        }

        using (answer)
        {
            var response = context.Response;
            response.StatusCode = (int)answer.StatusCode;
            foreach (var (name, values) in answer.Headers.Concat(answer.Content.Headers))
            {
                if (!Hop.Contains(name))
                {
                    response.Headers[name] = values.ToArray();
                }
            }

            // HolyArrs asks never to be shown inside another page. Inside this one it may be; still in no other site's.
            response.Headers.XFrameOptions = "SAMEORIGIN";
            if (response.Headers.ContentSecurityPolicy.Count > 0)
            {
                response.Headers.ContentSecurityPolicy = response.Headers.ContentSecurityPolicy.ToString().Replace("frame-ancestors 'none'", "frame-ancestors 'self'", StringComparison.Ordinal);
            }

            try
            {
                // Handed on piece by piece: HolyArrs keeps one answer open for live progress.
                await using var body = await answer.Content.ReadAsStreamAsync(context.RequestAborted);
                await response.StartAsync(context.RequestAborted);
                var piece = new byte[32 * 1024];
                int n;
                while ((n = await body.ReadAsync(piece, context.RequestAborted)) > 0)
                {
                    await response.Body.WriteAsync(piece.AsMemory(0, n), context.RequestAborted);
                    await response.Body.FlushAsync(context.RequestAborted);
                }
            }
            catch (OperationCanceledException) when (context.RequestAborted.IsCancellationRequested)
            {
                // The page was closed.
            }
            catch (Exception e) when (e is IOException or HttpRequestException)
            {
                context.Abort(); // HolyArrs stopped half way: a cut answer must not look like a whole one
            }
        }
    }

    private static async Task NotRunning(HttpContext context)
    {
        context.Response.StatusCode = StatusCodes.Status502BadGateway;
        context.Response.Headers.CacheControl = "no-store";
        if (!context.Request.Headers.Accept.ToString().Contains("text/html", StringComparison.OrdinalIgnoreCase))
        {
            return;
        }

        context.Response.ContentType = "text/html; charset=utf-8";
        await context.Response.WriteAsync(
            "<!doctype html><meta charset=utf-8><meta http-equiv=refresh content=5><title>HolyArrs</title>"
            + "<body style=\"background:#101010;color:#ddd;font:18px sans-serif;display:grid;place-content:center;height:90vh;text-align:center\">"
            + "<p>HolyArrs isn't running yet. This page tries again by itself.</p>"
            + "<p style=\"font-size:14px;color:#999\">Still here after a minute? In a terminal: sudo systemctl restart holyarrs</p>",
            context.RequestAborted);
    }
}
