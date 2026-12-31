using MediaBrowser.Controller.Entities;
using MediaBrowser.Controller.Library;
using Microsoft.Extensions.Hosting;
using Microsoft.Extensions.Logging;

namespace Jellyfin.Plugin.HolyArrsTab;

/// <summary>
/// Jellyfin forgets the folders of a library that was still empty when it
/// started, and then doesn't notice the first film that lands there until the
/// next daily scan. So when it has one, look once and start watching again.
/// </summary>
public sealed class Watch(ILibraryManager library, ILibraryMonitor monitor, IHostApplicationLifetime life, ILogger<Watch> log) : BackgroundService
{
    protected override async Task ExecuteAsync(CancellationToken stop)
    {
        try
        {
            var started = new TaskCompletionSource();
            using var a = life.ApplicationStarted.Register(() => started.TrySetResult());
            await started.Task.WaitAsync(stop).ConfigureAwait(false);
            // Jellyfin's own watching starts at the same moment; let it go first.
            await Task.Delay(TimeSpan.FromSeconds(3), stop).ConfigureAwait(false);
            if (Forgotten().Length == 0)
            {
                return;
            }

            await library.ValidateMediaLibrary(new Progress<double>(), stop).ConfigureAwait(false);
            monitor.Stop();
            monitor.Start();
            log.LogInformation("HolyArrs tab: looked through the libraries once, because an empty one wasn't being watched");
        }
        catch (OperationCanceledException) when (stop.IsCancellationRequested)
        {
        }
        catch (Exception e)
        {
            // Only a convenience: the daily scan still finds new films.
            log.LogWarning(e, "HolyArrs tab: couldn't start watching an empty library");
        }
    }

    /// <summary>The library folders that Jellyfin should be watching but doesn't know of.</summary>
    private string[] Forgotten()
    {
        var known = library.RootFolder.Children.OfType<Folder>().SelectMany(f => f.PhysicalLocations).ToHashSet();
        return library.GetVirtualFolders().SelectMany(f => f.Locations).Where(p => Directory.Exists(p) && !known.Contains(p)).ToArray();
    }
}
