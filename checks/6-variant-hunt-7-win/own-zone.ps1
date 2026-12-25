# Sets the system's time zone by its rules only (SetTimeZoneInformation), so that it has no name.
# -Start and -End: month, day of the week (0=Sun..6=Sat), week (1..5), hour[, minute]
param([int]$Bias, [int]$Summer, [int[]]$Start, [int[]]$End)
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class Zone {
  [StructLayout(LayoutKind.Sequential)] public struct Time { public ushort Year, Month, Weekday, Week, Hour, Minute, Second, Ms; }
  [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)] public struct Info {
    public int Bias;
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst=32)] public string Name; public Time End; public int StandardBias;
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst=32)] public string SummerName; public Time Start; public int SummerBias;
  }
  [StructLayout(LayoutKind.Sequential, Pack=4)] public struct Privilege { public int Count; public long Id; public int On; }
  [DllImport("kernel32", SetLastError=true, CharSet=CharSet.Unicode)] static extern bool SetTimeZoneInformation(ref Info z);
  [DllImport("kernel32")] static extern IntPtr GetCurrentProcess();
  [DllImport("advapi32", SetLastError=true)] static extern bool OpenProcessToken(IntPtr p, int a, out IntPtr t);
  [DllImport("advapi32", SetLastError=true, CharSet=CharSet.Unicode)] static extern bool LookupPrivilegeValue(string s, string n, out long l);
  [DllImport("advapi32", SetLastError=true)] static extern bool AdjustTokenPrivileges(IntPtr t, bool d, ref Privilege n, int l, IntPtr o, IntPtr r);
  static Time At(int[] d) {
    var t = new Time();
    if (d != null && d.Length >= 4) {
      t.Month = (ushort)d[0]; t.Weekday = (ushort)d[1]; t.Week = (ushort)d[2]; t.Hour = (ushort)d[3];
      if (d.Length >= 5) { t.Minute = (ushort)d[4]; }
    }
    return t;
  }
  public static string Set(int bias, int summer, int[] start, int[] end) {
    IntPtr token; long id;
    OpenProcessToken(GetCurrentProcess(), 0x28, out token);
    LookupPrivilegeValue(null, "SeTimeZonePrivilege", out id);
    var p = new Privilege { Count = 1, Id = id, On = 2 };
    AdjustTokenPrivileges(token, false, ref p, 0, IntPtr.Zero, IntPtr.Zero);
    var z = new Info { Bias = bias, Name = "Own time", End = At(end), SummerName = "Own summer", Start = At(start), SummerBias = summer };
    return SetTimeZoneInformation(ref z) ? "set" : "error " + Marshal.GetLastWin32Error();
  }
}
"@
[Zone]::Set($Bias, $Summer, $Start, $End)
