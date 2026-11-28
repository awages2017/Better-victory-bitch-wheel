// Project KAZ launcher (507KAZ Edition): pick the mode, turn frame generation
// on or off, and start the game through "Start 507KAZ Edition.cmd" beside it.
// Build: launcher\build.ps1 (the .NET Framework compiler that ships with Windows).
using System;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Text;
using System.IO;
using System.Windows.Forms;

[assembly: System.Reflection.AssemblyTitle("Project KAZ")]
[assembly: System.Reflection.AssemblyProduct("Project KAZ")]
[assembly: System.Reflection.AssemblyVersion("1.0.0.0")]

namespace ProjectKaz
{
    enum Mode { Performance, RayTraced }

    static class Theme
    {
        public static readonly Color Back = Color.FromArgb(12, 12, 12);
        public static readonly Color Side = Color.FromArgb(18, 18, 18);
        public static readonly Color Card = Color.FromArgb(28, 28, 28);
        public static readonly Color Line = Color.FromArgb(40, 40, 40);
        public static readonly Color Text = Color.FromArgb(240, 240, 240);
        public static readonly Color Dim = Color.FromArgb(140, 140, 140);
        public static readonly Color Gold = Color.FromArgb(252, 175, 23);
        public static readonly Color GoldDark = Color.FromArgb(200, 135, 10);

        public static Font Font(float size, FontStyle style = FontStyle.Regular)
        {
            foreach (var name in new[] { "Segoe UI Variable Display", "Segoe UI" })
            {
                using (var f = new Font(name, size, style))
                    if (f.Name == name) return new Font(name, size, style);
            }
            return new Font(FontFamily.GenericSansSerif, size, style);
        }
    }

    sealed class Settings
    {
        public Mode Mode = Mode.Performance;
        public bool FrameGen = true;
        static string FilePath
        {
            get
            {
                var dir = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "ProjectKAZ");
                Directory.CreateDirectory(dir);
                return Path.Combine(dir, "settings.ini");
            }
        }
        public static Settings Load()
        {
            var s = new Settings();
            try
            {
                foreach (var line in File.ReadAllLines(FilePath))
                {
                    var kv = line.Split('=');
                    if (kv.Length != 2) continue;
                    if (kv[0] == "mode") s.Mode = kv[1] == "rt" ? Mode.RayTraced : Mode.Performance;
                    if (kv[0] == "framegen") s.FrameGen = kv[1] != "0";
                }
            }
            catch { }
            return s;
        }
        public void Save()
        {
            try { File.WriteAllLines(FilePath, new[] { "mode=" + (Mode == Mode.RayTraced ? "rt" : "perf"), "framegen=" + (FrameGen ? "1" : "0") }); }
            catch { }
        }
    }

    /// A flat, owner-drawn control with hover state.
    class Flat : Control
    {
        protected bool Hover;
        public Flat()
        {
            SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer | ControlStyles.UserPaint | ControlStyles.ResizeRedraw | ControlStyles.SupportsTransparentBackColor, true);
            Cursor = Cursors.Hand;
            BackColor = Color.Transparent;
        }
        protected override void OnMouseEnter(EventArgs e) { Hover = true; Invalidate(); base.OnMouseEnter(e); }
        protected override void OnMouseLeave(EventArgs e) { Hover = false; Invalidate(); base.OnMouseLeave(e); }
        protected static GraphicsPath Round(RectangleF r, float radius)
        {
            var p = new GraphicsPath();
            float d = radius * 2;
            p.AddArc(r.X, r.Y, d, d, 180, 90);
            p.AddArc(r.Right - d, r.Y, d, d, 270, 90);
            p.AddArc(r.Right - d, r.Bottom - d, d, d, 0, 90);
            p.AddArc(r.X, r.Bottom - d, d, d, 90, 90);
            p.CloseFigure();
            return p;
        }
    }

    /// An entry of the sidebar's library.
    sealed class LibraryItem : Flat
    {
        public bool Selected;
        public string Title, Sub;
        public LibraryItem(string title, string sub) { Title = title; Sub = sub; Height = 64; }
        protected override void OnPaint(PaintEventArgs e)
        {
            var g = e.Graphics;
            g.SmoothingMode = SmoothingMode.AntiAlias;
            g.TextRenderingHint = TextRenderingHint.ClearTypeGridFit;
            var back = Selected ? Theme.Card : Hover ? Color.FromArgb(24, 24, 24) : Theme.Side;
            using (var b = new SolidBrush(back)) g.FillRectangle(b, ClientRectangle);
            if (Selected) using (var b = new SolidBrush(Theme.Gold)) g.FillRectangle(b, 0, 0, 4, Height);
            // A small tile in front of the name.
            var tile = new RectangleF(18, 14, 36, 36);
            using (var path = Round(tile, 6))
            using (var b = new LinearGradientBrush(tile, Selected ? Theme.Gold : Color.FromArgb(60, 60, 60), Selected ? Theme.GoldDark : Color.FromArgb(35, 35, 35), 45f))
                g.FillPath(b, path);
            using (var f = Theme.Font(10f, FontStyle.Bold))
            using (var b = new SolidBrush(Selected ? Color.Black : Theme.Text))
            {
                var sf = new StringFormat { Alignment = StringAlignment.Center, LineAlignment = StringAlignment.Center };
                g.DrawString(Title.Substring(0, 1), f, b, tile, sf);
            }
            using (var f = Theme.Font(10.5f, FontStyle.Bold)) using (var b = new SolidBrush(Theme.Text)) g.DrawString(Title, f, b, 66, 14);
            using (var f = Theme.Font(8.5f)) using (var b = new SolidBrush(Theme.Dim)) g.DrawString(Sub, f, b, 66, 34);
        }
    }

    /// The big play button.
    sealed class PlayButton : Flat
    {
        public PlayButton() { Size = new Size(220, 54); }
        protected override void OnPaint(PaintEventArgs e)
        {
            var g = e.Graphics;
            g.SmoothingMode = SmoothingMode.AntiAlias;
            g.TextRenderingHint = TextRenderingHint.ClearTypeGridFit;
            var r = new RectangleF(0.5f, 0.5f, Width - 1, Height - 1);
            using (var path = Round(r, 6))
            using (var b = new SolidBrush(Enabled ? (Hover ? Color.FromArgb(255, 196, 64) : Theme.Gold) : Theme.Line))
                g.FillPath(b, path);
            using (var f = Theme.Font(13f, FontStyle.Bold))
            using (var b = new SolidBrush(Color.Black))
            {
                var sf = new StringFormat { Alignment = StringAlignment.Center, LineAlignment = StringAlignment.Center };
                g.DrawString(Text, f, b, r, sf);
            }
        }
    }

    /// An on/off switch with a label.
    sealed class Toggle : Flat
    {
        public bool On;
        public string Label, Sub;
        public event EventHandler Changed;
        public Toggle(string label, string sub) { Label = label; Sub = sub; Height = 56; }
        protected override void OnClick(EventArgs e) { On = !On; Invalidate(); if (Changed != null) Changed(this, e); base.OnClick(e); }
        protected override void OnPaint(PaintEventArgs e)
        {
            var g = e.Graphics;
            g.SmoothingMode = SmoothingMode.AntiAlias;
            g.TextRenderingHint = TextRenderingHint.ClearTypeGridFit;
            var card = new RectangleF(0.5f, 0.5f, Width - 1, Height - 1);
            using (var path = Round(card, 8))
            using (var b = new SolidBrush(Hover ? Color.FromArgb(34, 34, 34) : Theme.Card))
                g.FillPath(b, path);
            using (var f = Theme.Font(10.5f, FontStyle.Bold)) using (var b = new SolidBrush(Theme.Text)) g.DrawString(Label, f, b, 16, 9);
            using (var f = Theme.Font(8.5f)) using (var b = new SolidBrush(Theme.Dim)) g.DrawString(Sub, f, b, 16, 30);
            var track = new RectangleF(Width - 66, Height / 2f - 12, 48, 24);
            using (var path = Round(track, 12))
            using (var b = new SolidBrush(On ? Theme.Gold : Color.FromArgb(70, 70, 70)))
                g.FillPath(b, path);
            var knob = new RectangleF(On ? track.Right - 22 : track.X + 2, track.Y + 2, 20, 20);
            using (var b = new SolidBrush(On ? Color.Black : Theme.Text)) g.FillEllipse(b, knob);
        }
    }

    /// A small text button of the title bar.
    sealed class BarButton : Flat
    {
        public string Glyph;
        public bool Danger;
        public BarButton(string glyph) { Glyph = glyph; Size = new Size(46, 36); }
        protected override void OnPaint(PaintEventArgs e)
        {
            var g = e.Graphics;
            if (Hover) using (var b = new SolidBrush(Danger ? Color.FromArgb(196, 43, 28) : Color.FromArgb(40, 40, 40))) g.FillRectangle(b, ClientRectangle);
            g.TextRenderingHint = TextRenderingHint.ClearTypeGridFit;
            using (var f = new Font("Segoe MDL2 Assets", 9f))
            using (var b = new SolidBrush(Theme.Text))
            {
                var sf = new StringFormat { Alignment = StringAlignment.Center, LineAlignment = StringAlignment.Center };
                g.DrawString(Glyph, f, b, ClientRectangle, sf);
            }
        }
    }

    sealed class Launcher : Form
    {
        readonly Settings settings = Settings.Load();
        readonly LibraryItem perf = new LibraryItem("Performance", "Best frame rate");
        readonly LibraryItem rt = new LibraryItem("Ray Traced", "Console lighting");
        readonly Toggle frameGen = new Toggle("Frame generation", "Doubles the frames shown (AMD FSR 3)");
        readonly PlayButton play = new PlayButton { Text = "PLAY" };
        readonly Panel hero = new Panel();
        string status = "";

        public Launcher()
        {
            Text = "Project KAZ";
            FormBorderStyle = FormBorderStyle.None;
            StartPosition = FormStartPosition.CenterScreen;
            Size = new Size(1100, 640);
            BackColor = Theme.Back;
            DoubleBuffered = true;
            try { Icon = Icon.ExtractAssociatedIcon(Application.ExecutablePath); } catch { }

            // Title bar: the wordmark, then minimize and close.
            var bar = new Panel { Dock = DockStyle.Top, Height = 36, BackColor = Theme.Back };
            bar.Paint += (s, e) =>
            {
                e.Graphics.TextRenderingHint = TextRenderingHint.ClearTypeGridFit;
                using (var f = Theme.Font(11f, FontStyle.Bold)) using (var b = new SolidBrush(Theme.Gold)) e.Graphics.DrawString("PROJECT", f, b, 16, 8);
                using (var f = Theme.Font(11f, FontStyle.Bold)) using (var b = new SolidBrush(Theme.Text)) e.Graphics.DrawString("KAZ", f, b, 88, 8);
                using (var f = Theme.Font(8.5f)) using (var b = new SolidBrush(Theme.Dim)) e.Graphics.DrawString("507KAZ Edition", f, b, 132, 11);
            };
            bar.MouseDown += Drag;
            var close = new BarButton("") { Dock = DockStyle.Right, Danger = true };
            close.Click += (s, e) => Close();
            var min = new BarButton("") { Dock = DockStyle.Right };
            min.Click += (s, e) => WindowState = FormWindowState.Minimized;
            bar.Controls.Add(min);
            bar.Controls.Add(close);

            // Sidebar: the library.
            var side = new Panel { Dock = DockStyle.Left, Width = 250, BackColor = Theme.Side };
            side.Paint += (s, e) =>
            {
                e.Graphics.TextRenderingHint = TextRenderingHint.ClearTypeGridFit;
                using (var f = Theme.Font(8f, FontStyle.Bold)) using (var b = new SolidBrush(Theme.Dim)) e.Graphics.DrawString("LIBRARY", f, b, 18, 18);
            };
            perf.SetBounds(0, 48, 250, 64);
            rt.SetBounds(0, 112, 250, 64);
            perf.Click += (s, e) => Pick(Mode.Performance);
            rt.Click += (s, e) => Pick(Mode.RayTraced);
            side.Controls.Add(perf);
            side.Controls.Add(rt);

            // The big panel.
            hero.Dock = DockStyle.Fill;
            hero.BackColor = Theme.Back;
            typeof(Panel).GetProperty("DoubleBuffered", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Instance).SetValue(hero, true, null);
            hero.Paint += PaintHero;
            hero.Resize += (s, e) => Place();
            frameGen.On = settings.FrameGen;
            frameGen.Changed += (s, e) => { settings.FrameGen = frameGen.On; settings.Save(); hero.Invalidate(); };
            play.Click += (s, e) => Start();
            hero.Controls.Add(frameGen);
            hero.Controls.Add(play);

            Controls.Add(hero);
            Controls.Add(side);
            Controls.Add(bar);
            // Always opens in Performance: Ray Traced runs only when picked, for that launch.
            Pick(Mode.Performance);
        }

        [System.Runtime.InteropServices.DllImport("user32.dll")] static extern bool ReleaseCapture();
        [System.Runtime.InteropServices.DllImport("user32.dll")] static extern IntPtr SendMessage(IntPtr h, int msg, int w, int l);
        void Drag(object sender, MouseEventArgs e)
        {
            if (e.Button != MouseButtons.Left) return;
            ReleaseCapture();
            SendMessage(Handle, 0xA1, 2, 0);
        }

        void Pick(Mode mode)
        {
            settings.Mode = mode;
            settings.Save();
            perf.Selected = mode == Mode.Performance;
            rt.Selected = mode == Mode.RayTraced;
            perf.Invalidate();
            rt.Invalidate();
            hero.Invalidate();
        }

        void Place()
        {
            int left = 48, bottom = hero.Height - 48;
            play.Location = new Point(left, bottom - play.Height);
            frameGen.SetBounds(left + play.Width + 24, bottom - 56, Math.Min(420, hero.Width - left - play.Width - 72), 56);
        }

        void PaintHero(object sender, PaintEventArgs e)
        {
            var g = e.Graphics;
            g.SmoothingMode = SmoothingMode.AntiAlias;
            g.TextRenderingHint = TextRenderingHint.AntiAliasGridFit;
            var r = hero.ClientRectangle;
            bool rtMode = settings.Mode == Mode.RayTraced;
            // The art: a sunset sky over a dark horizon, drawn here.
            var top = rtMode ? Color.FromArgb(255, 120, 60) : Color.FromArgb(255, 170, 60);
            var mid = rtMode ? Color.FromArgb(150, 40, 110) : Color.FromArgb(200, 70, 90);
            var low = Color.FromArgb(25, 15, 45);
            using (var b = new LinearGradientBrush(r, top, low, 90f))
            {
                var blend = new ColorBlend { Colors = new[] { top, mid, low, Theme.Back }, Positions = new[] { 0f, 0.38f, 0.72f, 1f } };
                b.InterpolationColors = blend;
                g.FillRectangle(b, r);
            }
            // A sun, and a skyline of palms and towers in silhouette.
            using (var b = new SolidBrush(Color.FromArgb(120, 255, 230, 160))) g.FillEllipse(b, r.Width * 0.62f, r.Height * 0.18f, 150, 150);
            var horizon = r.Height * 0.62f;
            var rnd = new Random(507);
            using (var b = new SolidBrush(Color.FromArgb(14, 10, 22)))
            {
                float x = 0;
                while (x < r.Width)
                {
                    float w = 18 + rnd.Next(40), h = 20 + rnd.Next(110);
                    g.FillRectangle(b, x, horizon - h, w, h + 400);
                    x += w + rnd.Next(6);
                }
                for (int i = 0; i < 7; i++)
                {
                    float px = 40 + i * (r.Width / 7f) + rnd.Next(40), ph = 120 + rnd.Next(80);
                    float tx = px + 14, ty = horizon - ph;
                    using (var pen = new Pen(Color.FromArgb(14, 10, 22), 6)) g.DrawBezier(pen, px, horizon, px + 2, horizon - ph * 0.5f, px + 10, horizon - ph * 0.8f, tx, ty);
                    // Fronds: out and up first, then drooping.
                    for (int k = 0; k < 8; k++)
                    {
                        float side = k % 2 == 0 ? 1 : -1, len = 40 + (k / 2) * 9 + rnd.Next(10);
                        float lift = 22 - (k / 2) * 9;
                        using (var pen = new Pen(Color.FromArgb(14, 10, 22), 5 - k / 3f) { StartCap = LineCap.Round, EndCap = LineCap.Triangle })
                            g.DrawBezier(pen, tx, ty, tx + side * len * 0.35f, ty - lift, tx + side * len * 0.8f, ty - lift * 0.4f, tx + side * len, ty + 14 + (k / 2) * 6);
                    }
                }
            }
            // Shade toward the bottom for the text and controls.
            using (var b = new LinearGradientBrush(new Rectangle(0, r.Height / 2, r.Width, r.Height / 2 + 1), Color.FromArgb(0, Theme.Back), Theme.Back, 90f))
                g.FillRectangle(b, 0, r.Height / 2, r.Width, r.Height / 2 + 1);

            using (var f = Theme.Font(9f, FontStyle.Bold)) using (var b = new SolidBrush(Theme.Gold)) g.DrawString(rtMode ? "RAY TRACED" : "PERFORMANCE", f, b, 48, r.Height - 250);
            using (var f = Theme.Font(34f, FontStyle.Bold)) using (var b = new SolidBrush(Theme.Text)) g.DrawString("PROJECT KAZ", f, b, 42, r.Height - 228);
            string line = rtMode
                ? "The game's own ray-traced lighting: shadowed skin, lit interiors. Heavier on RAM and fps."
                : "Our fastest build: no ray tracing, every speed-up on.";
            string fps = rtMode
                ? (settings.FrameGen ? "About 10-14 fps rendered, ~20-28 shown" : "About 10-14 fps")
                : (settings.FrameGen ? "About 18-22 fps rendered walking, ~36-44 shown" : "About 18-22 fps walking, 11-12 driving");
            using (var f = Theme.Font(10.5f)) using (var b = new SolidBrush(Theme.Text)) g.DrawString(line, f, b, 48, r.Height - 166);
            using (var f = Theme.Font(9f)) using (var b = new SolidBrush(Theme.Dim)) g.DrawString(fps + (status.Length > 0 ? "   ·   " + status : ""), f, b, 48, r.Height - 142);
        }

        void Start()
        {
            var dir = AppDomain.CurrentDomain.BaseDirectory;
            var script = Path.Combine(dir, "Start 507KAZ Edition.cmd");
            if (!File.Exists(script))
            {
                MessageBox.Show(this, "Put ProjectKAZ.exe in the same folder as \"Start 507KAZ Edition.cmd\".", "Project KAZ", MessageBoxButtons.OK, MessageBoxIcon.Warning);
                return;
            }
            if (!EnsureGamePath(dir)) return;
            var args = "";
            if (settings.Mode == Mode.RayTraced) args += " rt";
            if (!settings.FrameGen) args += " noframegen";
            settings.Save();
            var info = new ProcessStartInfo("cmd.exe", "/c \"\"" + script + "\"" + args + "\"")
            {
                WorkingDirectory = dir,
                UseShellExecute = false,
            };
            try
            {
                Process.Start(info);
                status = "Starting...";
                play.Enabled = false;
                hero.Invalidate();
                var t = new Timer { Interval = 2500 };
                t.Tick += (s, e) => { t.Stop(); WindowState = FormWindowState.Minimized; play.Enabled = true; status = ""; hero.Invalidate(); };
                t.Start();
            }
            catch (Exception ex)
            {
                MessageBox.Show(this, ex.Message, "Project KAZ", MessageBoxButtons.OK, MessageBoxIcon.Error);
            }
        }

        /// game-path.txt beside the start script names the game's
        /// game_scarlett_master.exe. When it is missing or points nowhere, the
        /// player picks the file once, and it is written there.
        bool EnsureGamePath(string dir)
        {
            var file = Path.Combine(dir, "game-path.txt");
            try
            {
                if (File.Exists(file))
                {
                    var known = File.ReadAllText(file).Trim().Trim('"');
                    if (known.Length > 0 && File.Exists(known)) return true;
                }
            }
            catch { }
            using (var pick = new OpenFileDialog
            {
                Title = "Project KAZ: pick your game's game_scarlett_master.exe",
                Filter = "game_scarlett_master.exe|game_scarlett_master.exe|Programs (*.exe)|*.exe",
                CheckFileExists = true,
            })
            {
                if (pick.ShowDialog(this) != DialogResult.OK) return false;
                try
                {
                    File.WriteAllText(file, pick.FileName, System.Text.Encoding.Default);
                }
                catch (Exception ex)
                {
                    MessageBox.Show(this, "Could not write game-path.txt: " + ex.Message, "Project KAZ", MessageBoxButtons.OK, MessageBoxIcon.Error);
                    return false;
                }
            }
            return true;
        }

        protected override void OnPaint(PaintEventArgs e)
        {
            base.OnPaint(e);
            using (var p = new Pen(Theme.Line)) e.Graphics.DrawRectangle(p, 0, 0, Width - 1, Height - 1);
        }

        [STAThread]
        static void Main()
        {
            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);
            Application.Run(new Launcher());
        }
    }
}
