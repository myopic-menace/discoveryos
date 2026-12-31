using MediaBrowser.Common.Configuration;
using MediaBrowser.Common.Plugins;
using MediaBrowser.Controller;
using MediaBrowser.Controller.Plugins;
using MediaBrowser.Model.Plugins;
using MediaBrowser.Model.Serialization;
using Microsoft.AspNetCore.Hosting;
using Microsoft.Extensions.DependencyInjection;

namespace Jellyfin.Plugin.HolyArrsTab;

/// <summary>Shows HolyArrs, running on this same computer, as a tab in Jellyfin.</summary>
public sealed class Plugin(IApplicationPaths paths, IXmlSerializer xml) : BasePlugin<BasePluginConfiguration>(paths, xml)
{
    public override Guid Id => new("5b1f0c1e-6a0d-4d43-9a57-6f3a2d6c8e21");
    public override string Name => "HolyArrs tab";
    public override string Description => "Shows HolyArrs, running on this computer, as a tab in Jellyfin.";
}

public sealed class Registration : IPluginServiceRegistrator
{
    public void RegisterServices(IServiceCollection services, IServerApplicationHost host)
        => services.AddSingleton<IStartupFilter, Web>().AddHostedService<Watch>();
}
