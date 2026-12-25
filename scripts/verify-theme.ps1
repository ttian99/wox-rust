param([string]$Directory="target/package/WoxRust-1.5.0-windows-x64")
$ErrorActionPreference='Stop'
Set-Location "$PSScriptRoot/.."
Add-Type @"
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class ThemeWindow {
    public delegate bool EnumProc(IntPtr h,IntPtr data);
    [DllImport("user32")] static extern bool EnumWindows(EnumProc cb,IntPtr data);
    [DllImport("user32")] static extern bool EnumChildWindows(IntPtr h,EnumProc cb,IntPtr data);
    [DllImport("user32")] static extern uint GetWindowThreadProcessId(IntPtr h,out uint pid);
    [DllImport("user32")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32")] static extern IntPtr GetParent(IntPtr h);
    [DllImport("user32")] static extern int GetDlgCtrlID(IntPtr h);
    [DllImport("user32",CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr h,StringBuilder name,int size);
    [DllImport("user32")] public static extern IntPtr GetDlgItem(IntPtr h,int id);
    [DllImport("user32")] public static extern bool PostMessageW(IntPtr h,uint msg,IntPtr w,IntPtr l);
    [DllImport("user32",CharSet=CharSet.Unicode)] static extern IntPtr SendMessageTimeoutW(IntPtr h,uint msg,IntPtr w,string s,uint flags,uint ms,out IntPtr result);
    static string Kind(IntPtr h) {
        var buf=new StringBuilder(128);
        GetClassName(h,buf,128);
        return buf.ToString();
    }
    public static IntPtr Find(int pid,string cls,bool visible) {
        IntPtr found=IntPtr.Zero;
        EnumWindows((h,_)=>{
            uint owner;
            GetWindowThreadProcessId(h,out owner);
            if(owner!=pid || (visible && !IsWindowVisible(h)) || Kind(h)!=cls)return true;
            found=h;return false;
        },IntPtr.Zero);
        return found;
    }
    public static IntPtr NameField(IntPtr picker) {
        IntPtr found=IntPtr.Zero;
        EnumChildWindows(picker,(h,_)=>{
            if(Kind(h)!="Edit" || !IsWindowVisible(h))return true;
            if(GetDlgCtrlID(h)!=1148 && GetDlgCtrlID(GetParent(h))!=1148 && GetDlgCtrlID(h)!=1152 && GetDlgCtrlID(h)!=1001)return true;
            found=h;return false;
        },IntPtr.Zero);
        return found;
    }
    public static void SetText(IntPtr h,string value) {
        IntPtr result;
        if(h==IntPtr.Zero || SendMessageTimeoutW(h,12,IntPtr.Zero,value,2,3000,out result)==IntPtr.Zero || result==IntPtr.Zero)
            throw new Exception("Cannot edit field");
    }
}
"@
function Wait-ThemeCondition([scriptblock]$Condition,[string]$Step){
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        if($app.HasExited){throw "Exited during $Step, code $($app.ExitCode)"}
        $result=& $Condition
        if($result -is [IntPtr]){if($result -ne [IntPtr]::Zero){return $result}}elseif($result){return $result}
        Start-Sleep -Milliseconds 100
    }while($timer.Elapsed.TotalSeconds -lt 12)
    throw "Timeout: $Step"
}
function Send-ThemeCommand([IntPtr]$Window,[int]$Control){
    if(![ThemeWindow]::PostMessageW($Window,273,$Control,0)){throw "Command failed: $Control"}
}
function Invoke-ThemePicker([int]$Action,[string]$Path){
    Send-ThemeCommand $prefs $Action
    $dialog=Wait-ThemeCondition { [ThemeWindow]::Find($app.Id,'#32770',$true) } 'open picker'
    $edit=Wait-ThemeCondition { [ThemeWindow]::NameField($dialog) } 'file name'
    Start-Sleep -Milliseconds 400
    [ThemeWindow]::SetText($edit,$Path)
    Start-Sleep -Milliseconds 150
    $ok=[ThemeWindow]::GetDlgItem($dialog,1)
    if(!$ok.ToInt64()){throw 'Missing native OK button'}
    [void][ThemeWindow]::PostMessageW($ok,0xF5,0,0)
    Start-Sleep -Milliseconds 500
    Wait-ThemeCondition { [ThemeWindow]::Find($app.Id,'#32770',$true) -ne $dialog } 'close picker' | Out-Null
}
$exe=(Resolve-Path "$Directory/wox-rust.exe").Path
$root=New-Item -ItemType Directory "target/m3-test-$([guid]::NewGuid())"
$homeDir=New-Item -ItemType Directory "$root/WoxRust"
$folder=New-Item -ItemType Directory "$root/主题 Theme"
$cfg="$homeDir/settings.json"
'{"version":1,"hotkey":"Ctrl+Alt+Shift+J","rows":7,"show_on_start":false}' | Set-Content $cfg
$previous=$env:LOCALAPPDATA
try {
    $env:LOCALAPPDATA=$root.FullName
    $app=Start-Process -FilePath $exe -ArgumentList '--verify-window' -WindowStyle Hidden -PassThru
} finally {$env:LOCALAPPDATA=$previous}
try {
    $launcher=Wait-ThemeCondition {[ThemeWindow]::Find($app.Id,'WoxRustVerify',$false)} 'launcher'
    [void][ThemeWindow]::PostMessageW($launcher,0x8003,0,0)
    $prefs=Wait-ThemeCondition {[ThemeWindow]::Find($app.Id,'WoxRustVerifyPreferences',$true)} 'settings'
    Send-ThemeCommand $prefs 44
    Start-Sleep -Milliseconds 300
    $colors='#102030 #FAFAFF #75AAFF'
    [ThemeWindow]::SetText([ThemeWindow]::GetDlgItem($prefs,220),$colors)
    [ThemeWindow]::SetText([ThemeWindow]::GetDlgItem($prefs,221),'12')
    [ThemeWindow]::SetText([ThemeWindow]::GetDlgItem($prefs,38),'84')
    Invoke-ThemePicker 225 $folder.FullName
    $theme=Wait-ThemeCondition {Get-ChildItem $folder.FullName -Filter '*.theme.json'} 'export file'
    $notice=Wait-ThemeCondition {[ThemeWindow]::Find($app.Id,'#32770',$true)} 'export notice'
    [void][ThemeWindow]::PostMessageW($notice,16,0,0)
    Wait-ThemeCondition {[ThemeWindow]::Find($app.Id,'#32770',$true) -eq [IntPtr]::Zero} 'dismiss notice' | Out-Null
    $data=Get-Content $theme.FullName -Raw|ConvertFrom-Json
    if($data.colors -ne $colors -or $data.radius -ne 12 -or $data.opacity -ne 84 -or $data.hotkey){throw 'Unexpected export'}
    'Native export passed'
    Send-ThemeCommand $prefs 174
    Start-Sleep -Milliseconds 250
    Invoke-ThemePicker 224 $theme.FullName
    Start-Sleep -Milliseconds 250
    if((Get-Content $cfg -Raw|ConvertFrom-Json).colors){throw 'Imported before save'}
    Send-ThemeCommand $prefs 1
    Wait-ThemeCondition {[ThemeWindow]::Find($app.Id,'WoxRustVerifyPreferences',$false) -eq [IntPtr]::Zero} 'save' | Out-Null
    $saved=Get-Content $cfg -Raw|ConvertFrom-Json
    if($saved.colors -ne $colors -or $saved.radius -ne 12 -or $saved.opacity -ne 84 -or $saved.rows -ne 7 -or $saved.hotkey -ne 'Ctrl+Alt+Shift+J'){throw 'Import mismatch'}
    'Native import and save passed'
} finally {
    if(!$app.HasExited){
        $launcher=[ThemeWindow]::Find($app.Id,'WoxRustVerify',$false)
        if($launcher -ne [IntPtr]::Zero){[void][ThemeWindow]::PostMessageW($launcher,16,0,0)}
        if(!$app.WaitForExit(4000)){$app.Kill();throw 'Isolated test instance did not exit normally'}
    }
}
