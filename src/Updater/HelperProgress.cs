// WaveBar 1.2.1: optional, non-activating UI only. It never makes install, trust or rollback decisions.
// .NET Framework 4.8, C# 5. References: System.Drawing and System.Windows.Forms.
using System;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.IO;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Windows.Forms;

internal sealed class HelperProgress : IDisposable
{
    readonly object gate = new object();
    Frame frame;
    Thread thread;
    bool started, stopped;
    int phase, done = -1, total;
    // At most one process-specific, visible settings panel may own the snapshot.
    internal static HelperProgress CaptureOwner(int processId)
    {
        var p = new HelperProgress();
        try { using (var dpi = new DpiScope()) { if (dpi.Physical && processId > 0) p.frame = FindFrame(processId); } }
        catch (Exception) { p.frame = null; }
        return p;
    }
    // Call before Ready, or once more immediately after Commit if the parent is still alive.
    internal void RefreshOwner()
    {
        try {
            lock (gate) {
                if (frame == null || started || stopped) return;
                using (var dpi = new DpiScope()) {
                    if (!dpi.Physical) { frame = null; return; }
                    if (Native.Owns(frame.Owner, frame.Pid)) {
                        Frame prior = frame, now = FindFrame(prior.Pid);
                        if (now != null) frame = now.Owner == prior.Owner ? now : null;
                        else {
                            // The positive Commit may race the app dismantling the old review HWND.
                            // Retain its last geometry ONLY for ordinary teardown with the exact same
                            // visible, unminimized owner rect, monitor and DPI; never guess a moved pane.
                            Native.R r;
                            bool tornDown = !Native.Owns(prior.Panel,prior.Pid) &&
                                Native.GetProp(prior.Owner,"WaveBar.Update.Ui.Panel1")==IntPtr.Zero;
                            if (!tornDown || !Native.ForegroundEligible(prior.Pid) || !Native.Usable(prior.Owner) ||
                                !prior.MonitorUnchanged() || Native.GetDpiForWindow(prior.Owner)!=(uint)prior.Dpi ||
                                !Native.GetWindowRect(prior.Owner,out r) || r.Rect!=prior.App) frame=null;
                        }
                    }
                }
            }
        } catch (Exception) { lock (gate) frame = null; }
    }
    internal void ShowAfterExit()
    {
        try {
            lock (gate) {
                if (frame == null || started || stopped) return;
                started = true;
                thread = new Thread(Run) { IsBackground = true, Name = "WaveBar install progress" };
                thread.SetApartmentState(ApartmentState.STA);
                thread.Start();
            }
        } catch (Exception) { /* A missing display never changes the transaction. */ }
    }
    // Reports completed, verified work units, not download bytes or estimates.
    internal void Report(int finished, int count)
    {
        lock (gate) {
            if (phase != 0 || stopped) return;
            if (count < 1 || finished < 0 || finished > count) { done = -1; total = 0; return; }
            if (total == count && finished < done) return;
            done = finished; total = count;
        }
    }
    internal void Restarting() { lock (gate) { if (phase == 0) { phase = 1; done = -1; total = 0; } } }
    internal void Restoring() { lock (gate) { phase = 2; done = -1; total = 0; } }
    public void Dispose()
    {
        Thread t;
        lock (gate) { stopped = true; t = thread; }
        // Never block relaunch or roll back because the UI is slow.
        try { if (t != null && Thread.CurrentThread != t && t.IsAlive) t.Join(150); }
        catch (Exception) { }
    }
    bool ReadState(out int s, out int n, out int t)
    { lock (gate) { s = phase; n = done; t = total; return !stopped; } }

    sealed class DpiScope : IDisposable
    {
        readonly IntPtr previous;
        public bool Physical { get { return previous != IntPtr.Zero; } }
        public DpiScope() {
            // Use physical display pixels on this thread only. No process-wide or system change.
            try {
                previous = Native.SetThreadDpiAwarenessContext(new IntPtr(-4));
                if (previous == IntPtr.Zero) previous = Native.SetThreadDpiAwarenessContext(new IntPtr(-3));
            } catch (EntryPointNotFoundException) { }
        }
        public void Dispose() { if (previous != IntPtr.Zero) Native.SetThreadDpiAwarenessContext(previous); }
    }

    sealed class Frame
    {
        public IntPtr Owner, Panel, Monitor;
        public int Pid, Lang, Theme, Scale, Dpi;
        public uint Input;
        public string Device;
        public Rectangle Bounds, Work, Screen, App;
        public bool MonitorUnchanged()
        {
            Native.MI mi; Native.R r = Native.R.From(Bounds);
            IntPtr m = Native.MonitorFromRect(ref r, 0);   // no nearest/primary fallback
            return m == Monitor && Native.MonitorInfo(m, out mi) &&
                string.Equals(mi.device, Device, StringComparison.OrdinalIgnoreCase) &&
                mi.work.Rect == Work && mi.monitor.Rect == Screen && Work.Contains(Bounds);
        }
    }
    static Frame FindFrame(int pid)
    {
        IntPtr found = IntPtr.Zero;
        bool duplicate = false;
        Native.EnumProc enumerate = delegate(IntPtr h, IntPtr unused) {
            if (Native.Owns(h, pid) && Native.Class(h) == "NowPlayingSettings" && Native.Usable(h)) {
                if (found != IntPtr.Zero) { duplicate = true; return false; }
                found = h;
            }
            return true;
        };
        Native.EnumWindows(enumerate, IntPtr.Zero);
        if (duplicate || found == IntPtr.Zero || !Native.ForegroundEligible(pid)) return null;
        return FrameFor(found, pid);
    }
    static Frame FrameFor(IntPtr owner, int pid)
    {
        IntPtr panel = Native.GetProp(owner, "WaveBar.Update.Ui.Panel1");
        if (!Native.Owns(panel,pid) || !Native.Usable(panel) ||
            Native.Class(panel) != "WaveBarUpdateReview11" || Native.GetWindow(panel,4) != owner) return null;
        int lang = Native.Id(owner,"Lang1") - 1, theme = Native.Id(owner,"Theme1") - 1;
        int scale = Native.Id(owner,"Scale1");
        if (LangIndex(lang) < 0 || !KnownTheme(theme) || scale < 500 || scale > 4000) return null;
        Native.R screen, client, app;
        var origin = new Native.Pt();
        if (!Native.GetWindowRect(owner,out app) || !Native.GetWindowRect(panel,out screen) || !Native.GetClientRect(owner,out client) ||
            !Native.ClientToScreen(owner, ref origin)) return null;
        IntPtr m = Native.MonitorFromWindow(owner,0);
        Native.MI mi;
        if (m == IntPtr.Zero || Native.MonitorFromWindow(panel,0) != m || !Native.MonitorInfo(m,out mi)) return null;
        var cb = new Rectangle(origin.x,origin.y,client.r-client.l,client.b-client.t);
        var visible = Rectangle.Intersect(cb,mi.work.Rect);
        var b = screen.Rect;
        int dpi = (int)Native.GetDpiForWindow(owner);
        if (dpi < 48 || dpi > 768 || !visible.Contains(b) ||
            b.Width < Px(279,scale) || b.Width > Px(881,scale) ||
            b.Height < Px(95,scale) || b.Height > Px(111,scale) ||
            Native.GetDpiForWindow(panel) != (uint)dpi) return null;
        // A transition during the sample must not produce a hybrid snapshot.
        Native.R again;
        if (Native.GetProp(owner,"WaveBar.Update.Ui.Panel1") != panel ||
            Native.Id(owner,"Lang1") != lang+1 || Native.Id(owner,"Theme1") != theme+1 ||
            Native.Id(owner,"Scale1") != scale || !Native.Usable(owner) || !Native.Usable(panel) ||
            !Native.GetWindowRect(panel,out again) || again.Rect != b) return null;
        return new Frame { Owner=owner, Panel=panel, Pid=pid, Monitor=m, Lang=lang, Theme=theme, Scale=scale,
            App=app.Rect, Dpi=dpi, Device=mi.device, Bounds=b, Work=mi.work.Rect, Screen=mi.monitor.Rect, Input=Native.LastInputTick() };
    }
    static int Px(int dip,int scale) { return (int)(((long)dip * scale + 500L) / 1000L); }
    static bool KnownTheme(int id) { return id==1 || id==2 || id==3 || id==5 || (id>=7 && id<=11); }
    static int LangIndex(int id) { switch(id){case 1:return 0;case 2:return 1;case 3:return 2;case 4:return 3;case 5:return 4;case 6:return 5;case 8:return 6;case 9:return 7;default:return -1;} }
    void Run()
    {
        try {
            using (var dpi = new DpiScope()) {
                if (!dpi.Physical) return;
                Application.SetUnhandledExceptionMode(UnhandledExceptionMode.ThrowException,true);
                Frame f; int s,n,t;
                lock (gate) { f=frame; }
                if (!ReadState(out s,out n,out t) || f==null || !f.MonitorUnchanged() ||
                    Native.Owns(f.Owner,f.Pid) || Native.Owns(f.Panel,f.Pid) || Native.Switched(f)) return;
                using (var pane = new Pane(this,f)) {
                    if (!pane.Prepare() || !ReadState(out s,out n,out t)) return;
                    pane.Show(); // WS_EX_NOACTIVATE + ShowWithoutActivation + never topmost
                    if (!pane.Visible || !pane.AcceptPlacement()) return;
                    pane.BeginTick();
                    while (pane.Visible && !pane.IsDisposed && pane.Pump()) { // OS message wait, no spin
                        Application.DoEvents();
                        if (!pane.Visible || pane.IsDisposed) break;
                        Native.MsgWaitForMultipleObjectsEx(0,IntPtr.Zero,40,0x04FF,4);
                    }
                }
            }
        } catch (Exception) { /* The headless transaction owns error handling, not the optional pane. */ }
    }
    // Short, native labels; separate text for progress and restart: an integral file count is not a percent.
    static readonly string[][] Phrases={
        new[]{"Installing","Установка","Instalowanie","Інсталяція","Installation","正在安装","Instalación","Installation"},
        new[]{"Restarting","Перезапуск","Ponowne uruchamianie","Перезапуск","Neustart","正在重启","Reinicio","Redémarrage"},
        new[]{"Restoring files","Восстановление","Przywracanie","Відновлення","Wiederherstellung","正在还原文件","Restauración","Restauration"},
        new[]{"Files: {0} / {1}","Файлы: {0} / {1}","Pliki: {0} / {1}","Файли: {0} / {1}","Dateien: {0} / {1}","文件：{0} / {1}","Archivos: {0} / {1}","Fichiers : {0} / {1}"}
    };
    sealed class Skin
    {
        public readonly Color Surface,Text,Muted,Accent,Border;
        internal Skin(int surface,int text,int muted,int accent,int border) {
            Surface=C(surface);Text=C(text);Muted=C(muted);Accent=C(accent);Border=C(border);
        }
        static Color C(int rgb) { return Color.FromArgb(unchecked((int)0xff000000)|rgb); }
        internal static Skin For(int id,bool highContrast) {
            if(highContrast) return new Skin(SystemColors.Window.ToArgb(),SystemColors.WindowText.ToArgb(),
                SystemColors.WindowText.ToArgb(),SystemColors.Highlight.ToArgb(),SystemColors.GrayText.ToArgb());
            // appearance::palette in WaveBar. 5 is the resolved auto-light theme, never an app setting.
            switch(id) {
            case 1:return new Skin(0x10141c,0xf1f8fa,0x95abb4,0x2befca,0x212f39);
            case 3:return new Skin(0x201632,0xf7f1ff,0xb5a4cf,0x5aeed4,0x3f2b57);
            case 5:return new Skin(0xffffff,0x20233c,0x666b83,0x604ed0,0xdce0ec);
            case 7:return new Skin(0x101f35,0xedf6ff,0x9ab5d4,0x66c2ff,0x26405c);
            case 8:return new Skin(0x11241d,0xedf8ee,0x9ebbac,0x95e79d,0x294637);
            case 9:return new Skin(0x09333c,0xe5fffd,0x93c7ca,0x38f5db,0x1c565e);
            case 10:return new Skin(0xffffff,0x361f32,0x725168,0xa32962,0xe4c8d7);
            case 11:return new Skin(0x281530,0xfff0fd,0xcca4cb,0xff68b5,0x522b52);
            default:return new Skin(0x161b26,0xeff6f7,0x99abb5,0x2becc9,0x28353f);
            }
        }
    }

    sealed class PaintAssets : IDisposable
    {
        IntPtr fontReg,heading,detail;
        Icon emblem;
        internal PaintAssets(int scale,int lang) {
            var a=Assembly.GetExecutingAssembly();
            if(lang!=6) {
                try { using (Stream s=a.GetManifestResourceStream("WaveBar.Update.Rubik")) {
                    if(s!=null && s.Length>8 && s.Length<=1048576) {
                        var bytes=new byte[(int)s.Length]; int at=0,k;
                        while (at<bytes.Length && (k=s.Read(bytes,at,bytes.Length-at))>0) at+=k;
                        uint n=0;
                        if(at==bytes.Length) fontReg=Native.AddFontMemResourceEx(bytes,(uint)bytes.Length,IntPtr.Zero,ref n);
                    }
                }} catch(Exception) {}
            }
            try { using (var s=a.GetManifestResourceStream("WaveBar.Update.Logo")) {
                if(s!=null && s.Length>8 && s.Length<1048576) {
                    using(var i=new Icon(s,Math.Max(16,Px(32,scale)),Math.Max(16,Px(32,scale)))) emblem=(Icon)i.Clone();
                }
            }} catch(Exception) {}
            string face = lang==6 ? "Microsoft YaHei UI" : fontReg!=IntPtr.Zero ? "Rubik" : "Segoe UI";
            heading = Native.MakeFont(Px(17,scale),600,face);
            detail  = Native.MakeFont(Px(13,scale),400,face);
        }
        public void Dispose() {
            if(emblem!=null) {emblem.Dispose();emblem=null;}
            if(heading!=IntPtr.Zero){Native.DeleteObject(heading);heading=IntPtr.Zero;}
            if(detail!=IntPtr.Zero){Native.DeleteObject(detail);detail=IntPtr.Zero;}
            if(fontReg!=IntPtr.Zero){Native.RemoveFontMemResourceEx(fontReg);fontReg=IntPtr.Zero;}
        }
        static void RoundFill(Graphics g,RectangleF rect,float radius,Color color) {
            if(rect.Width<=0 || rect.Height<=0) return;
            float d=Math.Min(Math.Max(0,2*radius),Math.Min(rect.Width,rect.Height));
            using(var brush=new SolidBrush(color)) {
                if(d<1) {g.FillRectangle(brush,rect);return;}
                using(var path=new GraphicsPath()) {
                    path.AddArc(rect.X,rect.Y,d,d,180,90);
                    path.AddArc(rect.Right-d,rect.Y,d,d,270,90);
                    path.AddArc(rect.Right-d,rect.Bottom-d,d,d,0,90);
                    path.AddArc(rect.X,rect.Bottom-d,d,d,90,90);
                    path.CloseFigure();g.FillPath(brush,path);
                }
            }
        }
        internal void Draw(Graphics g, Size size, int scale,int lang,int theme,int phase,int done,int total,double elapsed,bool animate,bool highContrast) {
            var colors=Skin.For(theme,highContrast);
            var all=new RectangleF(0,0,size.Width,size.Height);
            int k=LangIndex(lang);
            string title=Phrases[phase][k];
            string sub=phase==0 && done>=0 && total>0 ? string.Format(Phrases[3][k],done,total) : "WaveBar";
            g.Clear(colors.Surface); g.SmoothingMode=SmoothingMode.AntiAlias;g.PixelOffsetMode=PixelOffsetMode.HighQuality;
            int edge=Math.Max(1,Px(1,scale));
            RoundFill(g,all,Px(14,scale),colors.Border);
            all.Inflate(-edge,-edge);RoundFill(g,all,Math.Max(0,Px(14,scale)-edge),colors.Surface);
            int pad=Px(14,scale); bool wide=size.Width>=Px(500,scale); int x=wide?pad+Px(44,scale):pad;
            // Keep the preceding progress panel's fixed cancel slot. On the compact layout only
            // the caption can extend into the now-empty slot so "Ponowne uruchamianie" fits.
            int right=size.Width-pad-Px(96,scale)-Px(12,scale);
            int captionRight=wide?right:size.Width-pad;
            IntPtr dc=g.GetHdc();
            try {
                if (wide && emblem!=null) {
                    int icon=Px(32,scale);
                    Native.DrawIconEx(dc,pad,(size.Height-icon)/2,emblem.Handle,icon,icon,0,IntPtr.Zero,3);
                }
                Native.Text(dc,heading,title,new Rectangle(x,Px(8,scale),Math.Max(1,captionRight-x),Px(49,scale)-Px(8,scale)),colors.Text);
                Native.Text(dc,detail,sub,new Rectangle(x,Px(43,scale),Math.Max(1,captionRight-x),Px(70,scale)-Px(43,scale)),colors.Muted);
            } finally {g.ReleaseHdc(dc);}
            int y=Math.Max(Px(64,scale),size.Height-Px(18,scale)), bottom=size.Height-Px(11,scale), w=right-x;
            if(w<2 || bottom<=y) return;
            RoundFill(g,new RectangleF(x,y,w,bottom-y),Px(3,scale),colors.Border);
            int lo=0, len;
            if(phase==0 && done>=0 && total>0) { len=(int)((long)w*done/total); }
            else {
                len=Math.Max(1,w/4);
                double wave = animate ? ((elapsed%1800.0)/900.0) : .5;
                double f=wave<=1 ? wave : 2-wave;
                lo=(int)Math.Round((w-len)*Math.Max(0,Math.Min(1,f)));
            }
            if(len>0) RoundFill(g,new RectangleF(x+lo,y,len,bottom-y),Math.Min(Px(3,scale),len/2f),colors.Accent);
        }
    }

    sealed class Pane : Form
    {
        readonly HelperProgress state; readonly Frame f; readonly Stopwatch timer=Stopwatch.StartNew();
        PaintAssets assets;
        bool sealedPosition,motion,highContrast; int lastPhase=-1,lastDone=-2,lastTotal=-1;
        double lastCheck; IntPtr initialForeground; uint lastInput;
        internal Pane(HelperProgress owner,Frame frame) {
            state=owner;f=frame;
            AutoScaleMode=AutoScaleMode.None;FormBorderStyle=FormBorderStyle.None;StartPosition=FormStartPosition.Manual;
            ShowInTaskbar=false;TopMost=false;ControlBox=false;MinimizeBox=false;MaximizeBox=false;
            SizeGripStyle=SizeGripStyle.Hide;Text="WaveBar";AccessibleRole=AccessibleRole.StatusBar;
            TabStop=false;Bounds=f.Bounds;
            SetStyle(ControlStyles.AllPaintingInWmPaint|ControlStyles.UserPaint|ControlStyles.OptimizedDoubleBuffer,true);
        }
        protected override bool ShowWithoutActivation {get{return true;}}
        protected override CreateParams CreateParams {
            get {
                var c=base.CreateParams;
                c.ExStyle=(c.ExStyle|0x08000000|0x80) & ~0x40000; // NOACTIVATE | TOOLWINDOW; never APPWINDOW
                return c;
            }
        }
        internal bool Prepare() {
            // Complete all placement/identity checks while still hidden.
            IntPtr h=Handle;Bounds=f.Bounds;
            if(!AcceptPlacement())return false;
            assets = new PaintAssets(f.Scale,f.Lang);
            motion=Native.MotionEnabled();highContrast=SystemInformation.HighContrast;
            Native.RoundWindow(h,f.Bounds.Size,Px(22,f.Scale));
            if(!AcceptPlacement())return false;
            sealedPosition=true;return true;
        }
        internal bool AcceptPlacement() {
            Native.R now;return f.MonitorUnchanged() && Native.MonitorFromWindow(Handle,0)==f.Monitor &&
                Native.GetDpiForWindow(Handle)==(uint)f.Dpi && Native.GetWindowRect(Handle,out now) && now.Rect==f.Bounds;
        }
        internal void BeginTick() {initialForeground=Native.GetForegroundWindow();lastInput=Native.LastInputTick();}
        internal bool Pump() {
            int ph,n,t;if(!state.ReadState(out ph,out n,out t))return false;
            double m=timer.Elapsed.TotalMilliseconds;
            if(m-lastCheck>=120) {
                if(!AcceptPlacement())return false;
                var fg=Native.GetForegroundWindow();
                if (fg!=IntPtr.Zero && fg!=initialForeground && Native.LastInputTick()!=lastInput) return false;
                lastCheck=m;
            }
            bool stage=ph!=lastPhase;
            if(stage || lastDone!=n || lastTotal!=t || ((n<0 || ph!=0) && motion)) {
                lastPhase=ph;lastDone=n;lastTotal=t;
                if(stage) { AccessibleName=Phrases[ph][LangIndex(f.Lang)]+" · WaveBar"; AccessibilityNotifyClients(AccessibleEvents.NameChange,-1); }
                Invalidate();
            }
            return true;
        }
        protected override void OnPaintBackground(PaintEventArgs e) {}
        protected override void OnPaint(PaintEventArgs e) {
            int ph,n,t;
            if(assets!=null && state.ReadState(out ph,out n,out t))
                assets.Draw(e.Graphics,ClientSize,f.Scale,f.Lang,f.Theme,ph,n,t,timer.Elapsed.TotalMilliseconds,motion,highContrast);
        }
        protected override void WndProc(ref Message m) {
            if(m.Msg==0x21){m.Result=new IntPtr(3);return;} // MA_NOACTIVATE
            if(m.Msg==0x84){m.Result=new IntPtr(-1);return;} // HTTRANSPARENT
            if(sealedPosition && (m.Msg==0x2E0 || m.Msg==0x7E)) {Hide();return;} // DPI/topology change: never migrate alone
            if(sealedPosition && m.Msg==0x46 && m.LParam!=IntPtr.Zero) {
                var w=(Native.WP)Marshal.PtrToStructure(m.LParam,typeof(Native.WP));
                if(((w.flags&2)==0 && (w.x!=f.Bounds.X || w.y!=f.Bounds.Y)) ||
                    ((w.flags&1)==0 && (w.cx!=f.Bounds.Width || w.cy!=f.Bounds.Height))) {
                    w.flags=(w.flags | 0x80|0x10|2|1) & ~0x40; // hide, noactivate, nomove, nosize, no show
                    Marshal.StructureToPtr(w,m.LParam,false);
                    Native.PostMessage(m.HWnd,0x10,IntPtr.Zero,IntPtr.Zero);
                }
            }
            base.WndProc(ref m);
        }
        protected override void Dispose(bool disposing) {
            sealedPosition=false;
            if(disposing && assets!=null) {assets.Dispose();assets=null;}
            base.Dispose(disposing);
        }
    }
    internal void AttachRestartGeometry(ProcessStartInfo startInfo)
    {
        if(startInfo==null || startInfo.UseShellExecute) return;
        try {
            var env=startInfo.EnvironmentVariables;
            env.Remove("WAVEBAR_UPDATE_VIEW_V1"); env.Remove("WAVEBAR_UPDATE_DISPLAY_V1");
            Frame f;lock(gate){f=frame;}
            if(f==null) return;
            using(var ctx=new DpiScope()) {
                if(!ctx.Physical || !f.MonitorUnchanged() || string.IsNullOrEmpty(f.Device) || f.Device.Length>31) return;
                int[] v={f.App.Left,f.App.Top,f.App.Right,f.App.Bottom,f.Work.Left,f.Work.Top,f.Work.Right,f.Work.Bottom,f.Dpi};
                env["WAVEBAR_UPDATE_VIEW_V1"]=string.Join(",",Array.ConvertAll(v,x=>x.ToString(System.Globalization.CultureInfo.InvariantCulture)));
                env["WAVEBAR_UPDATE_DISPLAY_V1"]=f.Device;
            }
        } catch(Exception) { try { startInfo.EnvironmentVariables.Remove("WAVEBAR_UPDATE_VIEW_V1");startInfo.EnvironmentVariables.Remove("WAVEBAR_UPDATE_DISPLAY_V1"); } catch(Exception) {} }
    }

    static class Native
    {
        [StructLayout(LayoutKind.Sequential)] internal struct R {
            internal int l,t,r,b;
            internal Rectangle Rect {get{return Rectangle.FromLTRB(l,t,r,b);}}
            internal static R From(Rectangle x){return new R{l=x.Left,t=x.Top,r=x.Right,b=x.Bottom};}
        }
        [StructLayout(LayoutKind.Sequential)] internal struct Pt {internal int x,y;}
        [StructLayout(LayoutKind.Sequential)] internal struct WP {internal IntPtr hwnd,after;internal int x,y,cx,cy,flags;}
        [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)] internal struct MI {
            internal int size;internal R monitor,work;internal int flags;
            [MarshalAs(UnmanagedType.ByValTStr,SizeConst=32)]internal string device;
        }
        [StructLayout(LayoutKind.Sequential)] struct LI {internal uint size,tick;}
        internal delegate bool EnumProc(IntPtr h,IntPtr l);
        [DllImport("user32.dll")] internal static extern bool EnumWindows(EnumProc cb,IntPtr p);
        [DllImport("user32.dll")] internal static extern IntPtr GetWindow(IntPtr h,int cmd);
        [DllImport("user32.dll")] internal static extern bool GetWindowRect(IntPtr h,out R rect);
        [DllImport("user32.dll")] internal static extern bool GetClientRect(IntPtr h,out R rect);
        [DllImport("user32.dll")] internal static extern bool ClientToScreen(IntPtr h,ref Pt pt);
        [DllImport("user32.dll")] internal static extern IntPtr MonitorFromWindow(IntPtr h,uint flags);
        [DllImport("user32.dll")] internal static extern IntPtr MonitorFromRect(ref R r,uint flags);
        [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern bool GetMonitorInfoW(IntPtr m,ref MI info);
        [DllImport("user32.dll")] internal static extern uint GetDpiForWindow(IntPtr h);
        [DllImport("user32.dll")] internal static extern IntPtr SetThreadDpiAwarenessContext(IntPtr c);
        [DllImport("user32.dll")] static extern bool IsIconic(IntPtr h);
        [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
        [DllImport("user32.dll")] static extern bool IsWindow(IntPtr h);
        [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h,out uint pid);
        [DllImport("user32.dll",CharSet=CharSet.Unicode,EntryPoint="GetPropW")] internal static extern IntPtr GetProp(IntPtr h,string name);
        [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetClassNameW(IntPtr h,StringBuilder name,int cap);
        [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr h,int attr,out int value,int sz);
        [DllImport("dwmapi.dll")] static extern int DwmSetWindowAttribute(IntPtr h,int attr,ref int value,int sz);
        [DllImport("user32.dll")] internal static extern IntPtr GetForegroundWindow();
        [DllImport("user32.dll")] static extern bool GetLastInputInfo(ref LI i);
        [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern bool SystemParametersInfoW(uint action,uint p,out int n,uint u);
        [DllImport("user32.dll")] internal static extern uint MsgWaitForMultipleObjectsEx(uint count,IntPtr handles,uint ms,uint wake,uint flags);
        [DllImport("user32.dll",CharSet=CharSet.Unicode)] internal static extern bool PostMessage(IntPtr h,uint msg,IntPtr w,IntPtr l);
        [DllImport("gdi32.dll")] internal static extern IntPtr AddFontMemResourceEx(byte[] data,uint size,IntPtr res,ref uint count);
        [DllImport("gdi32.dll")] internal static extern bool RemoveFontMemResourceEx(IntPtr handle);
        [DllImport("gdi32.dll",CharSet=CharSet.Unicode)] static extern IntPtr CreateFontW(int height,int width,int esc,int orient,int weight,uint italic,uint underline,uint strike,uint charset,uint outp,uint clipp,uint quality,uint pitch,string face);
        [DllImport("gdi32.dll")] internal static extern bool DeleteObject(IntPtr h);
        [DllImport("gdi32.dll")] static extern IntPtr SelectObject(IntPtr h,IntPtr o);
        [DllImport("gdi32.dll")] static extern int SetBkMode(IntPtr dc,int mode);
        [DllImport("gdi32.dll")] static extern uint SetTextColor(IntPtr dc,uint v);
        [DllImport("gdi32.dll")] static extern IntPtr CreateRoundRectRgn(int x1,int y1,int x2,int y2,int w,int h);
        [DllImport("user32.dll")] static extern int SetWindowRgn(IntPtr h,IntPtr r,bool repaint);
        [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int DrawTextW(IntPtr dc,string s,int n,ref R r,uint flags);
        [DllImport("user32.dll")] internal static extern bool DrawIconEx(IntPtr dc,int x,int y,IntPtr i,int w,int h,uint step,IntPtr brush,uint flags);
        internal static bool MonitorInfo(IntPtr m,out MI mi) {mi=new MI{size=Marshal.SizeOf(typeof(MI))};return m!=IntPtr.Zero && GetMonitorInfoW(m,ref mi) && !string.IsNullOrEmpty(mi.device);}
        internal static bool Owns(IntPtr h,int pid) {uint id;return h!=IntPtr.Zero && IsWindow(h) && GetWindowThreadProcessId(h,out id)!=0 && id==(uint)pid;}
        internal static bool Usable(IntPtr h) {if(!IsWindowVisible(h)||IsIconic(h))return false;
            int c;try{return DwmGetWindowAttribute(h,14,out c,4)!=0 || c==0;}catch(EntryPointNotFoundException){return true;} }
        internal static string Class(IntPtr h){var b=new StringBuilder(80);return GetClassNameW(h,b,b.Capacity)>0?b.ToString():"";}
        internal static int Id(IntPtr h,string key){long v=GetProp(h,"WaveBar.Update.Ui."+key).ToInt64();return v>0&&v<=4000?(int)v:0;}
        internal static uint LastInputTick(){var i=new LI{size=(uint)Marshal.SizeOf(typeof(LI))};return GetLastInputInfo(ref i)?i.tick:0;}
        internal static bool ForegroundEligible(int pid){var fg=GetForegroundWindow();return fg==IntPtr.Zero || Owns(fg,pid);}
        internal static bool Switched(Frame f) {var fg=GetForegroundWindow();return fg!=IntPtr.Zero && !Owns(fg,f.Pid) && LastInputTick()!=f.Input;}
        internal static bool MotionEnabled(){int on;return !SystemParametersInfoW(0x1042,0,out on,0) || on!=0;}
        internal static IntPtr MakeFont(int px,int weight,string face){return CreateFontW(-Math.Max(8,px),0,0,0,weight,0,0,0,1,0,0,4,0,face);}
        internal static void Text(IntPtr dc,IntPtr font,string text,Rectangle rect,Color color) {
            var r=R.From(rect); var old=font==IntPtr.Zero?IntPtr.Zero:SelectObject(dc,font);
            int bk=SetBkMode(dc,1);uint c=SetTextColor(dc,(uint)(color.R|(color.G<<8)|(color.B<<16)));
            try {DrawTextW(dc,text,-1,ref r,0x04|0x20|0x800|0x8000);} // VCENTER | SINGLELINE | NOPREFIX | END_ELLIPSIS.
            finally {SetTextColor(dc,c);SetBkMode(dc,bk);if(old!=IntPtr.Zero && old!=new IntPtr(-1))SelectObject(dc,old);}
        }
        internal static void RoundWindow(IntPtr hwnd,Size size,int diameter){
            int pref=2,none=unchecked((int)0xfffffffe);
            try {if(DwmSetWindowAttribute(hwnd,33,ref pref,4)>=0) {DwmSetWindowAttribute(hwnd,34,ref none,4);return;}}catch(EntryPointNotFoundException){}
            var r=CreateRoundRectRgn(0,0,size.Width+1,size.Height+1,diameter,diameter);
            if(r!=IntPtr.Zero && SetWindowRgn(hwnd,r,false)==0)DeleteObject(r);
        }
    }
}
