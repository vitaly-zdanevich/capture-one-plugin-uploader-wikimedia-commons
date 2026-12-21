using System;
using System.Linq;
using PhaseOne.Plugin;

/// <summary>Ensure only post-processing is offered and file paths survive spaces.</summary>
static class WindowsTest
{
    public static void Main()
    {
        var bridge = new CommonsUploader.CommonsUploader();
        if (bridge.GetOpenWithActions(null, OpenWithPluginRole.Original).Any()) throw new Exception("Unexpected role");
        var action = bridge.GetOpenWithActions(null, OpenWithPluginRole.OpenWithPluginRolePostProcessOutput).Single();
        var files = new[] { @"C:\My Photos\A.jpg", @"C:\B.jpg" };
        var task = bridge.GetTasks(action, files).Single();
        if (CommonsUploader.CommonsUploader.Arguments(task.Files) != "\"C:\\My Photos\\A.jpg\" \"C:\\B.jpg\"")
            throw new Exception("Incorrect argument quoting");
    }
}
