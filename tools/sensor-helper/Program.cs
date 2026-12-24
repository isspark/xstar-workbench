using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.IO.Pipes;
using System.Reflection;
using System.Security.AccessControl;
using System.Security.Principal;
using System.ServiceProcess;
using System.Text;
using System.Threading;
using LibreHardwareMonitor.Hardware;

namespace XStarSensor
{
    internal sealed class UpdateVisitor : IVisitor
    {
        public void VisitComputer(IComputer computer) { computer.Traverse(this); }
        public void VisitHardware(IHardware hardware)
        {
            hardware.Update();
            foreach (IHardware sub in hardware.SubHardware) sub.Accept(this);
        }
        public void VisitSensor(ISensor sensor) { }
        public void VisitParameter(IParameter parameter) { }
    }

    internal sealed class SensorReader
    {
        private readonly Computer _computer;
        private readonly UpdateVisitor _visitor = new UpdateVisitor();
        private readonly List<SensorRow> _rows = new List<SensorRow>();

        private sealed class SensorRow
        {
            public string Id;
            public string Kind;
            public string Label;
            public string Hardware;
            public float Value;
        }

        public SensorReader()
        {
            _computer = new Computer
            {
                IsCpuEnabled = true,
                IsGpuEnabled = true,
                IsMotherboardEnabled = true,
                IsMemoryEnabled = true,
                IsStorageEnabled = true
            };
            _computer.Open();
        }

        public string Update()
        {
            _rows.Clear();
            try
            {
                _computer.Accept(_visitor);
                foreach (IHardware hardware in _computer.Hardware) Collect(hardware);
            }
            catch (Exception ex)
            {
                Console.Error.WriteLine("sensor update failed: " + ex.Message);
            }
            _rows.Sort(delegate (SensorRow a, SensorRow b)
            {
                int kind = KindOrder(a.Kind).CompareTo(KindOrder(b.Kind));
                return kind != 0 ? kind : string.CompareOrdinal(a.Label, b.Label);
            });
            return ToJson(_rows);
        }

        private void Collect(IHardware hardware)
        {
            string kind = KindOf(hardware.HardwareType);
            foreach (ISensor sensor in hardware.Sensors)
            {
                if (sensor.SensorType != SensorType.Temperature) continue;
                if (!sensor.Value.HasValue) continue;
                float value = sensor.Value.Value;
                if (float.IsNaN(value) || float.IsInfinity(value) || value < 1f || value >= 200f) continue;
                // LHM exposes ECMA-383/SPD thresholds (Critical High Limit,
                // Warning Temperature, ...) and resolution metadata as
                // temperature sensors; keep only real readings.
                string label = sensor.Name ?? "";
                string lower = label.ToLowerInvariant();
                if (lower.Contains("limit") || lower.Contains("resolution") || lower.Contains("warning") ||
                    lower.Contains("critical") || lower.Contains("threshold") || lower.Contains("hysteresis")) continue;
                _rows.Add(new SensorRow
                {
                    Id = "lhm:" + hardware.Identifier + "/" + sensor.Identifier,
                    Kind = kind,
                    Label = label,
                    Hardware = hardware.Name,
                    Value = value
                });
            }
            foreach (IHardware sub in hardware.SubHardware) Collect(sub);
        }

        private static string KindOf(HardwareType type)
        {
            string name = type.ToString().ToLowerInvariant();
            if (name.StartsWith("cpu")) return "cpu";
            if (name.StartsWith("gpu")) return "gpu";
            if (name.StartsWith("motherboard")) return "motherboard";
            if (name.StartsWith("memory")) return "memory";
            if (name.StartsWith("storage")) return "storage";
            return "other";
        }

        private static int KindOrder(string kind)
        {
            switch (kind)
            {
                case "cpu": return 0;
                case "gpu": return 1;
                case "motherboard": return 2;
                case "memory": return 3;
                case "storage": return 4;
                default: return 5;
            }
        }

        private static string ToJson(List<SensorRow> rows)
        {
            StringBuilder sb = new StringBuilder(1024);
            long ts = (long)(DateTime.UtcNow - new DateTime(1970, 1, 1, 0, 0, 0, DateTimeKind.Utc)).TotalMilliseconds;
            sb.Append("{\"v\":1,\"ts_ms\":").Append(ts.ToString(CultureInfo.InvariantCulture)).Append(",\"sensors\":[");
            for (int i = 0; i < rows.Count; i++)
            {
                if (i > 0) sb.Append(',');
                SensorRow row = rows[i];
                sb.Append("{\"id\":\"").Append(Escape(row.Id)).Append("\",\"kind\":\"").Append(Escape(row.Kind)).Append("\",\"label\":\"")
                  .Append(Escape(row.Label)).Append("\",\"hardware\":\"").Append(Escape(row.Hardware)).Append("\",\"value\":")
                  .Append(row.Value.ToString("0.0", CultureInfo.InvariantCulture)).Append('}');
            }
            sb.Append("]}");
            return sb.ToString();
        }

        private static string Escape(string value)
        {
            if (string.IsNullOrEmpty(value)) return "";
            StringBuilder sb = new StringBuilder(value.Length + 8);
            foreach (char c in value)
            {
                switch (c)
                {
                    case '"': sb.Append("\\\""); break;
                    case '\\': sb.Append("\\\\"); break;
                    case '\b': sb.Append("\\b"); break;
                    case '\f': sb.Append("\\f"); break;
                    case '\n': sb.Append("\\n"); break;
                    case '\r': sb.Append("\\r"); break;
                    case '\t': sb.Append("\\t"); break;
                    default:
                        if (c < 0x20) sb.Append("\\u").Append(((int)c).ToString("x4"));
                        else sb.Append(c);
                        break;
                }
            }
            return sb.ToString();
        }
    }

    internal sealed class SensorService : ServiceBase
    {
        private ManualResetEvent _stop;
        private Thread _thread;

        public SensorService()
        {
            ServiceName = Program.ServiceName;
            CanStop = true;
            CanShutdown = true;
        }

        protected override void OnStart(string[] args)
        {
            _stop = new ManualResetEvent(false);
            _thread = new Thread(delegate () { Program.RunWorker(_stop); });
            _thread.IsBackground = true;
            _thread.Start();
        }

        protected override void OnStop()
        {
            if (_stop != null) _stop.Set();
            if (_thread != null) _thread.Join(3000);
        }

        protected override void OnShutdown()
        {
            OnStop();
        }
    }

    internal static class Program
    {
        public const string ServiceName = "XStarSensor";
        private const string PipeName = "xstar-sensor-v1";
        private static volatile string _snapshot = "{\"v\":1,\"ts_ms\":0,\"sensors\":[]}";
        private static readonly AutoResetEvent UpdateSignal = new AutoResetEvent(false);

        private static int Main(string[] args)
        {
            string mode = args.Length > 0 ? args[0].ToLowerInvariant() : "";
            try
            {
                if (mode == "--service") { ServiceBase.Run(new SensorService()); return 0; }
                if (mode == "--install") return Install();
                if (mode == "--uninstall") return Uninstall();
                if (mode == "--once")
                {
                    SensorReader reader = new SensorReader();
                    Console.WriteLine(reader.Update());
                    return 0;
                }
                if (mode == "--console")
                {
                    ManualResetEvent stop = new ManualResetEvent(false);
                    Console.CancelKeyPress += delegate (object sender, ConsoleCancelEventArgs e) { e.Cancel = true; stop.Set(); };
                    RunWorker(stop);
                    return 0;
                }
                Console.Error.WriteLine("Usage: xstar-sensor-helper.exe --service | --install | --uninstall | --once | --console");
                return 2;
            }
            catch (Exception ex)
            {
                Console.Error.WriteLine(ex.Message);
                return 1;
            }
        }

        public static void RunWorker(ManualResetEvent stop)
        {
            SensorReader reader = null;
            try
            {
                reader = new SensorReader();
                _snapshot = reader.Update();
            }
            catch (Exception ex)
            {
                Console.Error.WriteLine("sensor init failed: " + ex.Message);
            }
            if (reader != null)
            {
                // Refresh only when a client actually reads the pipe. When XStar
                // is hidden and stops subscribing, the helper stays idle too.
                Thread updater = new Thread(delegate ()
                {
                    while (true)
                    {
                        UpdateSignal.WaitOne();
                        try { _snapshot = reader.Update(); }
                        catch (Exception ex) { Console.Error.WriteLine("sensor update failed: " + ex.Message); }
                    }
                });
                updater.IsBackground = true;
                updater.Start();
            }

            while (!stop.WaitOne(0))
            {
                NamedPipeServerStream server = null;
                try
                {
                    server = CreatePipeServer();
                    IAsyncResult wait = server.BeginWaitForConnection(null, null);
                    while (!wait.IsCompleted)
                    {
                        if (stop.WaitOne(50))
                        {
                            try { server.Dispose(); } catch { }
                            return;
                        }
                    }
                    server.EndWaitForConnection(wait);
                    using (StreamReader readerStream = new StreamReader(server, Encoding.UTF8, false, 1024, true))
                    using (StreamWriter writer = new StreamWriter(server, new UTF8Encoding(false), 1024, true))
                    {
                        writer.AutoFlush = true;
                        string request = readerStream.ReadLine();
                        if (request != null)
                        {
                            // Respond immediately with the latest snapshot and
                            // schedule one background refresh for the next read.
                            UpdateSignal.Set();
                            writer.WriteLine(_snapshot);
                            writer.Flush();
                            try { server.WaitForPipeDrain(); } catch { }
                            Thread.Sleep(15);
                        }
                    }
                    try { server.Disconnect(); } catch { }
                }
                catch (Exception ex)
                {
                    Console.Error.WriteLine("pipe error: " + ex.Message);
                    Thread.Sleep(200);
                }
                finally
                {
                    if (server != null) { try { server.Dispose(); } catch { } }
                }
            }
        }

        private static NamedPipeServerStream CreatePipeServer()
        {
            // The service runs as LocalSystem; grant interactive users access so
            // the non-elevated XStar process can read temperature snapshots.
            PipeSecurity security = new PipeSecurity();
            SecurityIdentifier users = new SecurityIdentifier(WellKnownSidType.AuthenticatedUserSid, null);
            security.AddAccessRule(new PipeAccessRule(users, PipeAccessRights.FullControl, AccessControlType.Allow));
            security.AddAccessRule(new PipeAccessRule(new SecurityIdentifier(WellKnownSidType.LocalSystemSid, null), PipeAccessRights.FullControl, AccessControlType.Allow));
            return new NamedPipeServerStream(PipeName, PipeDirection.InOut, 1, PipeTransmissionMode.Byte, PipeOptions.Asynchronous, 0, 0, security);
        }

        private static int Install()
        {
            string source = Path.GetDirectoryName(Assembly.GetExecutingAssembly().Location);
            string dest = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles), "XStar", "Sensor");
            string exe = Path.Combine(dest, "xstar-sensor-helper.exe");

            StopService();
            Directory.CreateDirectory(dest);
            foreach (string file in Directory.GetFiles(source))
            {
                string name = Path.GetFileName(file);
                if (name.EndsWith(".pdb", StringComparison.OrdinalIgnoreCase)) continue;
                string target = Path.Combine(dest, name);
                if (string.Equals(Path.GetFullPath(file), Path.GetFullPath(target), StringComparison.OrdinalIgnoreCase)) continue;
                File.Copy(file, target, true);
            }

            EnsurePawnIoDrivers(source);

            int exists = RunProcess("sc.exe", "query " + ServiceName);
            if (exists != 0)
            {
                string args = "create " + ServiceName + " binPath= \"\\\"" + exe + "\\\" --service\" start= auto DisplayName= \"XStar Sensor Helper\"";
                int created = RunProcess("sc.exe", args);
                if (created != 0) throw new Exception("failed to create service (" + created + ")");
            }
            RunProcess("sc.exe", "description " + ServiceName + " \"Optional hardware temperature helper for XStar Desktop.\"");
            int started = RunProcess("sc.exe", "start " + ServiceName);
            // 1056 = already running is acceptable on update.
            if (started != 0 && started != 1056) throw new Exception("failed to start service (" + started + ")");

            // Clean up the legacy OpenHardwareMonitor scheduled task and binary.
            RunProcess("schtasks.exe", "/Delete /TN XStarTemperatureSensor /F");
            RunProcess("taskkill.exe", "/IM OpenHardwareMonitor_x64.exe /F");
            try
            {
                string legacy = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "com.xstar.desktop", "temperature");
                if (Directory.Exists(legacy)) Directory.Delete(legacy, true);
            }
            catch { }
            return 0;
        }

        private static bool PawnIoInstalled()
        {
            string dir = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles), "PawnIO");
            return File.Exists(Path.Combine(dir, "PawnIOLib.dll")) || File.Exists(Path.Combine(dir, "PawnIOUtil.exe"));
        }

        /// LibreHardwareMonitor 0.9.6 reads CPU/motherboard sensors through the
        /// signed PawnIO kernel driver. Bundle its unmodified installer and run
        /// it silently from our already-elevated process when it is missing.
        private static void EnsurePawnIoDrivers(string source)
        {
            if (PawnIoInstalled()) return;
            string setup = Path.Combine(source, "PawnIO_setup.exe");
            if (!File.Exists(setup)) return;
            RunProcess(setup, "-install -silent");
            // 0 = installed, 3010 = installed with reboot pending. If it still
            // fails, the helper keeps running and the UI explains the missing
            // driver through the sensor status flag.
        }

        private static int Uninstall()
        {
            StopService();
            RunProcess("sc.exe", "delete " + ServiceName);
            string dest = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles), "XStar", "Sensor");
            try
            {
                if (Directory.Exists(dest))
                {
                    foreach (string file in Directory.GetFiles(dest))
                    {
                        try { File.Delete(file); } catch { }
                    }
                    try { Directory.Delete(dest, true); } catch { }
                }
            }
            catch { }
            return 0;
        }

        private static void StopService()
        {
            int query = RunProcess("sc.exe", "query " + ServiceName);
            if (query != 0) return;
            RunProcess("sc.exe", "stop " + ServiceName);
            for (int i = 0; i < 30; i++)
            {
                Thread.Sleep(200);
                string output = RunCapture("sc.exe", "query " + ServiceName);
                if (output.IndexOf("STOPPED", StringComparison.OrdinalIgnoreCase) >= 0 || RunProcess("sc.exe", "query " + ServiceName) != 0) return;
            }
            Thread.Sleep(500);
        }

        private static int RunProcess(string file, string arguments)
        {
            ProcessStartInfo info = new ProcessStartInfo(file, arguments);
            info.UseShellExecute = false;
            info.CreateNoWindow = true;
            info.RedirectStandardOutput = true;
            info.RedirectStandardError = true;
            using (Process process = Process.Start(info))
            {
                process.StandardOutput.ReadToEnd();
                process.StandardError.ReadToEnd();
                process.WaitForExit(20000);
                return process.HasExited ? process.ExitCode : 1;
            }
        }

        private static string RunCapture(string file, string arguments)
        {
            try
            {
                ProcessStartInfo info = new ProcessStartInfo(file, arguments);
                info.UseShellExecute = false;
                info.CreateNoWindow = true;
                info.RedirectStandardOutput = true;
                info.RedirectStandardError = true;
                using (Process process = Process.Start(info))
                {
                    string output = process.StandardOutput.ReadToEnd();
                    process.WaitForExit(5000);
                    return output;
                }
            }
            catch { return ""; }
        }
    }
}
