param([int]$Bias, [int]$Summer, [int[]]$Start, [int[]]$End)
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class Z {
  [StructLayout(LayoutKind.Sequential)] public struct ST { public ushort Y, M, D, N, h, m, s, ms; }
  [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)] public struct TZI { public int Bias; [MarshalAs(UnmanagedType.ByValTStr, SizeConst=32)] public string SN; public ST SD; public int SB; [MarshalAs(UnmanagedType.ByValTStr, SizeConst=32)] public string DN; public ST DD; public int DB; }
  [StructLayout(LayoutKind.Sequential, Pack=4)] public struct TP { public int Count; public long Luid; public int Attr; }
  [DllImport("kernel32", SetLastError=true, CharSet=CharSet.Unicode)] public static extern bool SetTimeZoneInformation(ref TZI z);
  [DllImport("kernel32")] static extern IntPtr GetCurrentProcess();
  [DllImport("advapi32", SetLastError=true)] static extern bool OpenProcessToken(IntPtr p, int a, out IntPtr t);
  [DllImport("advapi32", SetLastError=true, CharSet=CharSet.Unicode)] static extern bool LookupPrivilegeValue(string s, string n, out long l);
  [DllImport("advapi32", SetLastError=true)] static extern bool AdjustTokenPrivileges(IntPtr t, bool d, ref TP n, int l, IntPtr o, IntPtr r);
  static ST At(int[] d) { var s = new ST(); if (d != null && d.Length == 4) { s.M = (ushort)d[0]; s.D = (ushort)d[1]; s.N = (ushort)d[2]; s.h = (ushort)d[3]; } return s; }
  public static string Set(int bias, int summer, int[] start, int[] end) {
    IntPtr t; long l; OpenProcessToken(GetCurrentProcess(), 0x28, out t); LookupPrivilegeValue(null, "SeTimeZonePrivilege", out l);
    var p = new TP { Count = 1, Luid = l, Attr = 2 }; AdjustTokenPrivileges(t, false, ref p, 0, IntPtr.Zero, IntPtr.Zero);
    var z = new TZI { Bias = bias, SN = "Own time", DN = "Own summer", DB = summer, DD = At(start), SD = At(end) };
    return SetTimeZoneInformation(ref z) ? "set" : "error " + Marshal.GetLastWin32Error();
  }
}
"@
[Z]::Set($Bias, $Summer, $Start, $End)
