using System;
using System.Collections.Generic;

// Minimal stand-in used only to compile the Windows bridge in CI.
namespace PhaseOne.Plugin
{
    public interface IOpenWithPlugin
    {
        IEnumerable<PluginAction> GetOpenWithActions(IDictionary<string, int> info, OpenWithPluginRole role);
        IEnumerable<FileHandlingPluginTask> GetTasks(PluginAction action, IEnumerable<string> files);
        PluginActionOpenWithResult StartOpenWithTask(FileHandlingPluginTask task, ReportProgress progress);
    }
    public enum OpenWithPluginRole { Original, OpenWithPluginRolePostProcessOutput }
    public class PluginAction { public PluginAction(string title, string id) {} }
    public class PluginException : Exception { public PluginException(string message) : base(message) {} }
    public delegate void ReportProgress();
    public class FileHandlingPluginTask
    {
        public string[] Files;
        public FileHandlingPluginTask(Guid id, PluginAction action, string[] files) { Files = files; }
    }
    public class PluginActionOpenWithResult
    {
        public bool SupressNotifications;
        public PluginActionOpenWithResult(bool ok) {}
    }
}
