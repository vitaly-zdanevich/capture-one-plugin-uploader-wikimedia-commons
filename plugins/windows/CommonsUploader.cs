using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using PhaseOne.Plugin;

namespace CommonsUploader
{
    /// <summary>Pass JPEG export paths to the Rust review application as one batch.</summary>
    public sealed class CommonsUploader : IOpenWithPlugin
    {
        /// <summary>Offer the action on rendered exports, keeping original RAWs out.</summary>
        public IEnumerable<PluginAction> GetOpenWithActions(IDictionary<string, int> info, OpenWithPluginRole role)
        {
            if (role == OpenWithPluginRole.OpenWithPluginRolePostProcessOutput)
                yield return new PluginAction("Upload to Wikimedia Commons", "commons.review");
        }

        /// <summary>Keep a multi-selection together for batch renaming.</summary>
        public IEnumerable<FileHandlingPluginTask> GetTasks(PluginAction action, IEnumerable<string> files)
        {
            yield return new FileHandlingPluginTask(Guid.NewGuid(), action, files.ToArray());
        }

        /// <summary>Windows filenames cannot contain quotation marks. Reject malformed inputs.</summary>
        internal static string Arguments(IEnumerable<string> paths)
        {
            return string.Join(" ", paths.Select(path => {
                if (string.IsNullOrWhiteSpace(path) || path.Contains("\"") || path.EndsWith("\\"))
                    throw new PluginException("Invalid export path.");
                return "\"" + path + "\"";
            }));
        }

        /// <summary>Report handoff only. The user approves publication in the form.</summary>
        public PluginActionOpenWithResult StartOpenWithTask(FileHandlingPluginTask task, ReportProgress progress)
        {
            string directory = Path.GetDirectoryName(typeof(CommonsUploader).Assembly.Location);
            string exe = Path.Combine(directory, "commons-uploader.exe");
            if (!File.Exists(exe))
                exe = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                    "CaptureOne", "Plugins", "org.vitaly.commons", "commons-uploader.exe");
            using (Process child = Process.Start(new ProcessStartInfo(exe, Arguments(task.Files)) {
                UseShellExecute = false, CreateNoWindow = true
            }))
            {
                if (child == null) throw new PluginException("Could not start Commons Uploader.");
            }
            return new PluginActionOpenWithResult(true) { SupressNotifications = true };
        }
    }
}
