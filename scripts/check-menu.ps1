param([Parameter(Mandatory)][int]$ProcessId)
$ErrorActionPreference = 'Stop'
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class MenuCheck {
 [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern IntPtr FindWindow(string cls,string title);
 [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h,out uint id);
 [DllImport("user32.dll")] static extern IntPtr SendMessageTimeoutW(IntPtr h,uint msg,IntPtr w,IntPtr l,uint flags,uint timeout,out IntPtr result);
 [DllImport("user32.dll")] static extern bool GetGUIThreadInfo(uint thread,ref Info info);
 [StructLayout(LayoutKind.Sequential)] struct Info {
   public int size,flags;
   public IntPtr active,focus,capture,menuOwner,move,caret;
   public int left,top,right,bottom;
 }
 public static void Check(uint pid) {
   IntPtr window = FindWindow("ExileChecker.Tray","ExileChecker");
   uint owner;
   uint thread = GetWindowThreadProcessId(window,out owner);
   if (thread == 0 || owner != pid) throw new Exception("Wrong tray owner");
   IntPtr result;
   // Send the icon callback synchronously, as Explorer may do.
   if (SendMessageTimeoutW(window,0x8001,(IntPtr)1,(IntPtr)0x205,2,2000,out result)==IntPtr.Zero)
      throw new Exception("Right-click callback timed out");
   Info info = new Info();
   info.size = Marshal.SizeOf(info);
   for (int i=0;i<50;i++) {
     System.Threading.Thread.Sleep(30);
     if (GetGUIThreadInfo(thread,ref info) && info.menuOwner == window && (info.flags & 16)!=0) {
       SendMessageTimeoutW(window,0x1f,IntPtr.Zero,IntPtr.Zero,2,2000,out result);
       return;
     }
   }
   throw new Exception("No popup menu opened");
 }
}
"@
[MenuCheck]::Check($ProcessId)
'Right-click opened a native popup owned by ExileChecker.'
