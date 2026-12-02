#[cfg(any(windows, test))]
mod path;

use std::env;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::{SystemTime, UNIX_EPOCH};

include!(concat!(env!("OUT_DIR"), "/payload.rs"));

const VERSION: &str = env!("CARGO_PKG_VERSION");
const LICENSE: &str = include_str!("../../LICENSE");
const NOTICES: &str = include_str!("../../THIRD_PARTY_NOTICES.txt");
const README: &str = include_str!("../../README.md");
const INSTALL_NAME: &str = "AgentsSessionExplorer";
const OWNER_FILE: &str = ".ase-install.json";

#[derive(serde::Serialize, serde::Deserialize)]
struct Ownership {
    version: String,
    install_dir: String,
    path_added: bool,
}

#[derive(serde::Deserialize)]
struct RegistryPathSnapshot {
    system_value: String,
    system_kind: String,
    user_value: String,
}

struct PlannedPathChange {
    before: path::PathValue,
    after: path::PathValue,
    path_added: bool,
}

fn main() -> ExitCode {
    match run(env::args().skip(1).collect()) {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!("ase installer: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: Vec<String>) -> Result<u8, String> {
    if args.as_slice() == ["--install-elevated"] {
        return install_elevated().map(|_| 0);
    }
    if args.as_slice() == ["--uninstall-elevated"] {
        return uninstall_elevated().map(|_| 0);
    }
    let action = match args.as_slice() {
        [] => "install",
        [arg] if arg == "install" => "install",
        [arg] if arg == "uninstall" => "uninstall",
        [arg] if arg == "--help" || arg == "-h" => {
            println!("ASE Windows installer {VERSION}\n\nRun with no arguments to install, or use uninstall to remove the managed installation. Administrator approval is requested through Windows UAC.");
            return Ok(0);
        }
        _ => return Err("usage: ase-installer [install|uninstall]".to_owned()),
    };
    elevate(action)
}

fn elevate(action: &str) -> Result<u8, String> {
    if CLI_PAYLOAD.is_empty() {
        return Err("this build has no embedded ase.exe; use the release packaging script".to_owned());
    }
    let exe = env::current_exe().map_err(|e| format!("locate installer: {e}"))?;
    let child_arg = if action == "install" { "--install-elevated" } else { "--uninstall-elevated" };
    let exe_ps = ps_quote(&exe.to_string_lossy());
    let command = format!("$ErrorActionPreference = 'Stop'; try {{ $p = Start-Process -FilePath '{exe_ps}' -ArgumentList '{child_arg}' -Verb RunAs -Wait -PassThru -ErrorAction Stop; if ($null -eq $p) {{ exit 1 }}; exit $p.ExitCode }} catch {{ $e = $_.Exception; while ($null -ne $e) {{ if ($e -is [ComponentModel.Win32Exception] -and $e.NativeErrorCode -eq 1223) {{ exit 1223 }}; $e = $e.InnerException }}; [Console]::Error.WriteLine($_.Exception.Message); exit 1 }}");
    let status = Command::new("powershell.exe")
        .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "AllSigned", "-Command", &command])
        .status()
        .map_err(|e| format!("start Windows elevation prompt: {e}"))?;
    match status.code() {
        Some(0) => Ok(0),
        Some(code) => Err(format!("elevated operation failed with exit code {code}; no success is claimed")),
        None => Err("elevated operation terminated without an exit code".to_owned()),
    }
}

fn install_elevated() -> Result<(), String> {
    if CLI_PAYLOAD.is_empty() {
        return Err("embedded CLI payload is empty".to_owned());
    }
    let root = install_root()?;
    let parent = root.parent().ok_or("installation path has no parent")?;
    if !parent.is_dir() {
        return Err(format!("machine-wide installation parent {} is unavailable", parent.display()));
    }
    let previous = read_ownership(&root)?;
    if root.exists() && previous.is_none() {
        return Err(format!("{} already exists and is not an installer-managed installation; it was left unchanged", root.display()));
    }
    if previous.is_some() {
        validate_owned_tree(&root)?;
    }
    let path_change = plan_install_path(&root, previous.as_ref())?;
    let stage = sibling(&root, "stage")?;
    let backup = sibling(&root, "backup")?;
    clean_stale(&stage)?;
    fs::create_dir(&stage).map_err(|e| format!("create staging directory: {e}"))?;
    if let Err(error) = secure_stage(&stage) {
        let _ = fs::remove_dir_all(&stage);
        return Err(error);
    }
    let result = install_staged(&root, &stage, &backup, previous, path_change);
    if result.is_err() {
        let _ = fs::remove_dir_all(&stage);
    }
    result
}

fn install_staged(root: &Path, stage: &Path, backup: &Path, previous: Option<Ownership>, path_change: PlannedPathChange) -> Result<(), String> {
    let staged_exe = stage.join("ase.exe");
    fs::write(&staged_exe, CLI_PAYLOAD).map_err(|e| format!("write staged ase.exe: {e}"))?;
    fs::write(stage.join("README.md"), README).map_err(|e| format!("write usage guide: {e}"))?;
    fs::write(stage.join("LICENSE"), LICENSE).map_err(|e| format!("write license: {e}"))?;
    fs::write(stage.join("THIRD_PARTY_NOTICES.txt"), NOTICES).map_err(|e| format!("write notices: {e}"))?;
    let self_exe = env::current_exe().map_err(|e| format!("locate installer executable: {e}"))?;
    fs::copy(self_exe, stage.join("ase-installer.exe")).map_err(|e| format!("copy uninstaller: {e}"))?;
    let mut ownership = previous.unwrap_or(Ownership {
        version: VERSION.to_owned(), install_dir: root.to_string_lossy().into_owned(), path_added: false,
    });
    ownership.version = VERSION.to_owned();
    ownership.install_dir = root.to_string_lossy().into_owned();
    ownership.path_added = path_change.path_added;
    fs::write(stage.join(OWNER_FILE), serde_json::to_vec(&ownership).map_err(|e| e.to_string())?)
        .map_err(|e| format!("write ownership marker: {e}"))?;

    let had_old = root.exists();
    if had_old {
        fs::rename(root, backup).map_err(|e| format!("stage current managed installation for upgrade: {e}"))?;
    }
    if let Err(error) = fs::rename(stage, root) {
        if had_old { let _ = fs::rename(backup, root); }
        return Err(format!("activate staged installation: {error}"));
    }
    let registry = registry_script("install", root, &path_change);
    match run_powershell_encoded(&registry) {
        Ok(status) if status.success() => {}
        Ok(status) => {
            rollback_directory(root, backup, had_old)?;
            return Err(format!("PATH/registration update failed (exit {:?}); installation was rolled back", status.code()));
        }
        Err(error) => {
            rollback_directory(root, backup, had_old)?;
            return Err(format!("PATH/registration update failed: {error}; installation was rolled back"));
        }
    }
    if had_old {
        fs::remove_dir_all(backup).map_err(|e| format!("new version installed, but old backup could not be removed: {e}"))?;
    }
    println!("Installed ASE {VERSION} in {}. Open a new PowerShell window to use ase from PATH.", root.display());
    Ok(())
}

fn uninstall_elevated() -> Result<(), String> {
    let root = install_root()?;
    let Some(ownership) = read_ownership(&root)? else {
        println!("No installer-managed installation was found; nothing was changed.");
        return Ok(());
    };
    validate_owned_tree(&root)?;
    let snapshot = query_registry_paths()?;
    let before = path_value(&snapshot)?;
    let after = if ownership.path_added {
        path::remove_owned_entry(&before, &root.to_string_lossy())
    } else {
        before.clone()
    };
    let path_change = PlannedPathChange { before, after, path_added: ownership.path_added };
    let backup = sibling(&root, "uninstall")?;
    fs::rename(&root, &backup).map_err(|e| format!("stage installer-owned files for safe uninstall: {e}"))?;
    let script = registry_script("uninstall", &root, &path_change);
    match run_powershell_encoded(&script) {
        Ok(status) if status.success() => {}
        Ok(status) => {
            fs::rename(&backup, &root).map_err(|e| format!("uninstall failed and installation restore failed: {e}"))?;
            return Err(format!("PATH/registration update failed (exit {:?}); installation was restored", status.code()));
        }
        Err(error) => {
            fs::rename(&backup, &root).map_err(|e| format!("uninstall failed ({error}) and installation restore failed: {e}"))?;
            return Err(format!("PATH/registration update failed: {error}; installation was restored"));
        }
    }
    if let Err(error) = fs::remove_dir_all(&backup) {
        let restore = PlannedPathChange {
            before: path_change.after.clone(),
            after: path_change.before.clone(),
            path_added: path_change.path_added,
        };
        let rollback = registry_script("install", &root, &restore);
        let registry_restored = run_powershell_encoded(&rollback)
            .is_ok_and(|status| status.success());
        if registry_restored {
            fs::rename(&backup, &root).map_err(|e| format!("file cleanup failed ({error}); registry was restored but installation restore failed: {e}"))?;
            return Err(format!("could not remove installer-owned files ({error}); PATH, registration and installation were restored"));
        }
        return Err(format!("could not remove installer-owned files ({error}); PATH/registration rollback failed and files remain at {}", backup.display()));
    }
    println!("Removed the installer-managed ASE installation. User data, project skills and indexes were not touched.");
    Ok(())
}

fn plan_install_path(root: &Path, previous: Option<&Ownership>) -> Result<PlannedPathChange, String> {
    let snapshot = query_registry_paths()?;
    let before = path_value(&snapshot)?;
    let entry = root.to_string_lossy();
    if let Some(conflict) = path::has_conflicting_executable(&snapshot.user_value, &entry) {
        return Err(format!("PATH conflict: user PATH entry '{conflict}' already resolves an ase.exe; it was left unchanged"));
    }
    let after = path::add_owned_entry(&before, &entry)
        .map_err(|_| "system PATH already resolves an ase.exe outside the installer directory; the existing installation was left unchanged".to_owned())?;
    let path_added = path::contains_entry(&before.value, &entry)
        .then(|| previous.is_some_and(|owner| owner.path_added))
        .unwrap_or(true);
    Ok(PlannedPathChange { before, after, path_added })
}

fn path_value(snapshot: &RegistryPathSnapshot) -> Result<path::PathValue, String> {
    let expandable = match snapshot.system_kind.as_str() {
        "ExpandString" => true,
        "String" => false,
        _ => return Err(format!("system PATH has unsupported registry type {}", snapshot.system_kind)),
    };
    Ok(path::PathValue { value: snapshot.system_value.clone(), expandable })
}

fn query_script() -> &'static str {
    r#"
$ErrorActionPreference = 'Stop'
$key = [Microsoft.Win32.Registry]::LocalMachine.OpenSubKey('SYSTEM\CurrentControlSet\Control\Session Manager\Environment', $false)
if ($null -eq $key) { throw 'Cannot open system environment registry key.' }
try {
  $kind = $key.GetValueKind('Path').ToString()
  $value = [string]$key.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
  $user = [Environment]::GetEnvironmentVariable('Path', 'User')
  @{ system_value = $value; system_kind = $kind; user_value = [string]$user } | ConvertTo-Json -Compress
} finally { $key.Dispose() }
"#
}

fn query_registry_paths() -> Result<RegistryPathSnapshot, String> {
    let output = run_powershell_capture(query_script()).map_err(|e| format!("read system PATH: {e}"))?;
    serde_json::from_str(output.trim().trim_start_matches('\u{feff}'))
        .map_err(|e| format!("parse system PATH snapshot: {e}"))
}

fn install_root() -> Result<PathBuf, String> {
    let base = env::var_os("ProgramFiles").map(PathBuf::from).ok_or("ProgramFiles is not defined")?;
    Ok(base.join(INSTALL_NAME))
}

fn read_ownership(root: &Path) -> Result<Option<Ownership>, String> {
    let metadata = match fs::symlink_metadata(root) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("inspect installation path {}: {error}", root.display())),
    };
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err("installation path is not a regular directory".to_owned());
    }
    let marker = root.join(OWNER_FILE);
    let marker_metadata = fs::symlink_metadata(&marker).map_err(|e| format!("cannot verify ownership marker {}: {e}", marker.display()))?;
    if !marker_metadata.is_file() || marker_metadata.file_type().is_symlink() {
        return Err("ownership marker is not a regular file".to_owned());
    }
    let data = fs::read(&marker).map_err(|e| format!("cannot read ownership marker {}: {e}", marker.display()))?;
    let owner: Ownership = serde_json::from_slice(&data).map_err(|e| format!("invalid ownership marker: {e}"))?;
    if !Path::new(&owner.install_dir).eq(root) {
        return Err("ownership marker points to a different installation directory".to_owned());
    }
    Ok(Some(owner))
}

fn validate_owned_tree(root: &Path) -> Result<(), String> {
    const OWNED_FILES: [&str; 6] = ["ase.exe", "ase-installer.exe", "README.md", "LICENSE", "THIRD_PARTY_NOTICES.txt", OWNER_FILE];
    for entry in fs::read_dir(root).map_err(|e| format!("inspect installer-owned files: {e}"))? {
        let entry = entry.map_err(|e| format!("inspect installer-owned file entry: {e}"))?;
        let kind = entry.file_type().map_err(|e| format!("inspect installer-owned file type: {e}"))?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !kind.is_file() || !OWNED_FILES.iter().any(|owned| name.eq_ignore_ascii_case(owned)) {
            return Err(format!("installation contains unowned data at {}; upgrade/uninstall left it untouched", entry.path().display()));
        }
    }
    Ok(())
}

fn sibling(root: &Path, kind: &str) -> Result<PathBuf, String> {
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map_err(|e| e.to_string())?.as_nanos();
    let parent = root.parent().ok_or("installation directory has no parent")?;
    Ok(parent.join(format!(".{INSTALL_NAME}-{kind}-{}-{stamp}", std::process::id())))
}

fn clean_stale(path: &Path) -> Result<(), String> {
    if path.exists() { fs::remove_dir_all(path).map_err(|e| format!("remove stale staging directory: {e}"))?; }
    Ok(())
}

fn rollback_directory(root: &Path, backup: &Path, had_old: bool) -> Result<(), String> {
    fs::remove_dir_all(root).map_err(|e| format!("remove failed new installation: {e}"))?;
    if had_old {
        fs::rename(backup, root).map_err(|e| format!("restore previous installation: {e}"))?;
    }
    Ok(())
}

fn secure_stage(stage: &Path) -> Result<(), String> {
    let script = secure_stage_script(stage);
    let status = run_powershell_encoded(&script).map_err(|e| format!("set safe Program Files ACL: {e}"))?;
    if status.success() { Ok(()) } else { Err(format!("set safe Program Files ACL failed (exit {:?})", status.code())) }
}

fn secure_stage_script(stage: &Path) -> String {
    let path = ps_quote(&stage.to_string_lossy());
    format!(r#"
$ErrorActionPreference = 'Stop'
$path = '{path}'
$acl = Get-Acl -LiteralPath $path
$acl.SetAccessRuleProtection($true, $false)
foreach ($sid in @('S-1-5-18','S-1-5-32-544')) {{
  $identity = (New-Object System.Security.Principal.SecurityIdentifier($sid)).Translate([System.Security.Principal.NTAccount])
  $rule = New-Object System.Security.AccessControl.FileSystemAccessRule($identity,'FullControl','ContainerInherit,ObjectInherit','None','Allow')
  $acl.AddAccessRule($rule)
}}
$identity = (New-Object System.Security.Principal.SecurityIdentifier('S-1-5-32-545')).Translate([System.Security.Principal.NTAccount])
$rule = New-Object System.Security.AccessControl.FileSystemAccessRule($identity,'ReadAndExecute','ContainerInherit,ObjectInherit','None','Allow')
$acl.AddAccessRule($rule)
Set-Acl -LiteralPath $path -AclObject $acl
"#)
}

fn ps_quote(value: &str) -> String { value.replace('\'', "''") }

fn registry_script(action: &str, root: &Path, change: &PlannedPathChange) -> String {
    let directory = ps_quote(&root.to_string_lossy());
    let before = base64_encode(change.before.value.as_bytes());
    let after = base64_encode(change.after.value.as_bytes());
    let kind = if change.before.expandable { "ExpandString" } else { "String" };
    format!(r#"
$ErrorActionPreference = 'Stop'
$installDir = '{directory}'
$entry = $installDir
$expected = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String('{before}'))
$next = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String('{after}'))
$expectedKind = '{kind}'
$envKey = [Microsoft.Win32.Registry]::LocalMachine.OpenSubKey('SYSTEM\CurrentControlSet\Control\Session Manager\Environment', $true)
if ($null -eq $envKey) {{ throw 'Cannot open system environment registry key for writing.' }}
$uninstallPath = 'SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\AgentsSessionExplorer'
$uninstall = [Microsoft.Win32.Registry]::LocalMachine.OpenSubKey($uninstallPath, $true)
try {{
  if ($null -ne $uninstall) {{
    $registeredLocation = [string]$uninstall.GetValue('InstallLocation', '')
    $ownsRegistration = $false
    if (-not [string]::IsNullOrWhiteSpace($registeredLocation)) {{
      try {{
        $registeredFullPath = [IO.Path]::GetFullPath($registeredLocation).TrimEnd('\')
        $installFullPath = [IO.Path]::GetFullPath($installDir).TrimEnd('\')
        $ownsRegistration = [StringComparer]::OrdinalIgnoreCase.Equals($registeredFullPath, $installFullPath)
      }} catch {{ $ownsRegistration = $false }}
    }}
    if (-not $ownsRegistration) {{ throw 'The uninstall registration belongs to another installation; it was left unchanged.' }}
  }} elseif ('{action}' -eq 'uninstall') {{
    $uninstall = $null
  }}
  $actualKind = $envKey.GetValueKind('Path').ToString()
  $current = [string]$envKey.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
  if ($actualKind -cne $expectedKind -or $current -cne $expected) {{ throw 'System PATH changed during installation; no stale PATH snapshot was written.' }}
  $registrationNames = @('DisplayName', 'DisplayVersion', 'InstallLocation', 'DisplayIcon', 'UninstallString', 'NoModify', 'NoRepair', 'PathEntry', 'PathAdded')
  $registrationSnapshot = @{{}}
  if ($null -ne $uninstall) {{
    foreach ($name in $registrationNames) {{
      if ($uninstall.GetValueNames() -contains $name) {{
        $registrationSnapshot[$name] = [PSCustomObject]@{{ Exists = $true; Value = $uninstall.GetValue($name, $null, [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames); Kind = $uninstall.GetValueKind($name) }}
      }} else {{
        $registrationSnapshot[$name] = [PSCustomObject]@{{ Exists = $false }}
      }}
    }}
  }}
  $createdRegistration = $false
  $pathChanged = $false
  try {{
    if ('{action}' -eq 'install') {{
      if ($null -eq $uninstall) {{
        $uninstall = [Microsoft.Win32.Registry]::LocalMachine.CreateSubKey($uninstallPath)
        $createdRegistration = $true
      }}
      $uninstall.SetValue('DisplayName', 'ASE')
      $uninstall.SetValue('DisplayVersion', '{version}')
      $uninstall.SetValue('InstallLocation', $installDir)
      $uninstall.SetValue('DisplayIcon', (Join-Path $installDir 'ase.exe'))
      $uninstall.SetValue('UninstallString', ('"' + (Join-Path $installDir 'ase-installer.exe') + '" uninstall'))
      $uninstall.SetValue('NoModify', 1, [Microsoft.Win32.RegistryValueKind]::DWord)
      $uninstall.SetValue('NoRepair', 1, [Microsoft.Win32.RegistryValueKind]::DWord)
      $uninstall.SetValue('PathEntry', $entry)
      $uninstall.SetValue('PathAdded', [int]('{path_added}' -eq 'True'), [Microsoft.Win32.RegistryValueKind]::DWord)
    }}
    if ($next -cne $current) {{
      $valueKind = [Enum]::Parse([Microsoft.Win32.RegistryValueKind], $actualKind)
      $envKey.SetValue('Path', $next, $valueKind)
      $pathChanged = $true
    }}
    if ('{action}' -eq 'uninstall' -and $null -ne $uninstall) {{
      $registeredLocation = [string]$uninstall.GetValue('InstallLocation', '')
      if (-not [StringComparer]::OrdinalIgnoreCase.Equals([IO.Path]::GetFullPath($registeredLocation).TrimEnd('\'), [IO.Path]::GetFullPath($installDir).TrimEnd('\'))) {{ throw 'The uninstall registration changed during removal; it was left unchanged.' }}
      [Microsoft.Win32.Registry]::LocalMachine.DeleteSubKey($uninstallPath, $false)
    }}
  }} catch {{
    $rollbackErrors = [Collections.Generic.List[string]]::new()
    if ($pathChanged) {{
      try {{ $envKey.SetValue('Path', $current, [Enum]::Parse([Microsoft.Win32.RegistryValueKind], $actualKind)) }} catch {{ $rollbackErrors.Add("restore system PATH: $($_.Exception.Message)") }}
    }}
    if ('{action}' -eq 'install') {{
      if ($createdRegistration) {{
        if ($uninstall) {{ $uninstall.Dispose(); $uninstall = $null }}
        try {{ [Microsoft.Win32.Registry]::LocalMachine.DeleteSubKey($uninstallPath, $false) }} catch {{ $rollbackErrors.Add("remove new uninstall registration: $($_.Exception.Message)") }}
      }} elseif ($null -ne $uninstall) {{
        foreach ($name in $registrationNames) {{
          $saved = $registrationSnapshot[$name]
          try {{
            if ($saved.Exists) {{ $uninstall.SetValue($name, $saved.Value, $saved.Kind) }} else {{ $uninstall.DeleteValue($name, $false) }}
          }} catch {{ $rollbackErrors.Add("restore registration value ${{name}}: $($_.Exception.Message)") }}
        }}
      }}
    }}
    if ($rollbackErrors.Count -gt 0) {{ throw "Registry transaction failed ($($_.Exception.Message)); rollback also failed: $($rollbackErrors -join '; ')" }}
    throw
  }}
}} finally {{ $envKey.Dispose(); if ($uninstall) {{ $uninstall.Dispose() }} }}
try {{ $signature = '[DllImport("user32.dll", SetLastError=true, CharSet=CharSet.Auto)] public static extern IntPtr SendMessageTimeout(IntPtr hWnd, uint Msg, UIntPtr wParam, string lParam, uint fuFlags, uint uTimeout, out UIntPtr lpdwResult);'; Add-Type -MemberDefinition $signature -Name NativeMethods -Namespace Win32; $result = [UIntPtr]::Zero; [Win32.NativeMethods]::SendMessageTimeout([IntPtr]0xffff, 0x001A, [UIntPtr]::Zero, 'Environment', 2, 5000, [ref]$result) | Out-Null }} catch {{ }}
"#,
        directory = directory,
        before = before,
        after = after,
        kind = kind,
        action = action,
        version = VERSION,
        path_added = change.path_added,
    )
}


#[cfg(windows)]
fn run_powershell_capture(script: &str) -> io::Result<String> {
    let utf16 = script.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>();
    let encoded = base64_encode(&utf16);
    let output = Command::new(OsStr::new("powershell.exe"))
        .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "AllSigned", "-EncodedCommand", &encoded])
        .output()?;
    if !output.status.success() {
        return Err(io::Error::other(String::from_utf8_lossy(&output.stderr).trim().to_owned()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(not(windows))]
fn run_powershell_capture(_script: &str) -> io::Result<String> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "installer requires Windows"))
}
#[cfg(windows)]
fn run_powershell_encoded(script: &str) -> io::Result<std::process::ExitStatus> {
    let utf16 = script.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>();
    let encoded = base64_encode(&utf16);
    Command::new(OsStr::new("powershell.exe"))
        .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "AllSigned", "-EncodedCommand", &encoded])
        .status()
}

#[cfg(not(windows))]
fn run_powershell_encoded(_script: &str) -> io::Result<std::process::ExitStatus> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "installer requires Windows"))
}

fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut result = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let a = chunk[0];
        let b = *chunk.get(1).unwrap_or(&0);
        let c = *chunk.get(2).unwrap_or(&0);
        result.push(TABLE[(a >> 2) as usize] as char);
        result.push(TABLE[(((a & 3) << 4) | (b >> 4)) as usize] as char);
        result.push(if chunk.len() > 1 { TABLE[(((b & 15) << 2) | (c >> 6)) as usize] as char } else { '=' });
        result.push(if chunk.len() > 2 { TABLE[(c & 63) as usize] as char } else { '=' });
    }
    result
}

#[cfg(test)]
mod lifecycle_tests {
    use super::*;

    fn scratch() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("target")
            .join(format!(
                "ase-installer-test-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .expect("clock")
                    .as_nanos()
            ))
    }

    #[test]
    fn failed_activation_restores_previous_installation() {
        let base = scratch();
        let root = base.join("install");
        let backup = base.join("backup");
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&root).expect("new install directory");
        fs::create_dir_all(&backup).expect("previous install directory");
        fs::write(root.join("ase.exe"), b"new").expect("write staged binary");
        fs::write(backup.join("ase.exe"), b"previous").expect("write previous binary");

        rollback_directory(&root, &backup, true).expect("restore previous installation");

        assert_eq!(fs::read(root.join("ase.exe")).expect("restored binary"), b"previous");
        assert!(!backup.exists());
        fs::remove_dir_all(base).expect("remove isolated test data");
    }

    #[test]
    fn absent_installation_is_an_idempotent_uninstall() {
        let root = scratch().join("not-installed");
        assert!(read_ownership(&root).expect("inspect absent installation").is_none());
    }

    #[test]
    fn unowned_installation_files_block_cleanup_without_deleting_user_data() {
        let root = scratch().join("preserve-user-data");
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("fixture install directory");
        let canary = root.join("user-canary.txt");
        fs::write(&canary, b"preserve").expect("write user canary");

        let error = validate_owned_tree(&root).expect_err("unowned data must block cleanup");

        assert!(error.contains("unowned data"));
        assert_eq!(fs::read(&canary).expect("user canary remains"), b"preserve");
        fs::remove_dir_all(root).expect("remove fixture data");
    }


    #[cfg(windows)]
    #[test]
    fn uninstall_registration_conflict_and_concurrent_path_edit_are_non_destructive() {
        let suffix = format!(
            "ASE-Installer-Test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        );
        let environment_key = format!("Software\\{suffix}\\Environment");
        let uninstall_key = format!("Software\\{suffix}\\Uninstall");
        let root = Path::new("C:\\Program Files\\AgentsSessionExplorer");
        let change = PlannedPathChange {
            before: path::PathValue {
                value: "%SystemRoot%\\system32;".to_owned(),
                expandable: true,
            },
            after: path::PathValue {
                value: "%SystemRoot%\\system32;C:\\Program Files\\AgentsSessionExplorer".to_owned(),
                expandable: true,
            },
            path_added: true,
        };
        let mut transaction = registry_script("install", root, &change)
            .replace(
                "[Microsoft.Win32.Registry]::LocalMachine",
                "[Microsoft.Win32.Registry]::CurrentUser",
            )
            .replace(
                "SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment",
                &environment_key,
            )
            .replace(
                "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\AgentsSessionExplorer",
                &uninstall_key,
            );
        let notification = transaction
            .find("\ntry { $signature")
            .expect("environment notification section");
        transaction.truncate(notification);

        let uninstall_change = PlannedPathChange {
            before: path::PathValue {
                value: "%SystemRoot%\\system32;C:\\Program Files\\AgentsSessionExplorer".to_owned(),
                expandable: true,
            },
            after: path::PathValue {
                value: "%SystemRoot%\\system32;".to_owned(),
                expandable: true,
            },
            path_added: true,
        };
        let mut uninstall_transaction = registry_script("uninstall", root, &uninstall_change)
            .replace(
                "[Microsoft.Win32.Registry]::LocalMachine",
                "[Microsoft.Win32.Registry]::CurrentUser",
            )
            .replace(
                "SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment",
                &environment_key,
            )
            .replace(
                "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\AgentsSessionExplorer",
                &uninstall_key,
            );
        let uninstall_notification = uninstall_transaction
            .find("\ntry { $signature")
            .expect("environment notification section");
        uninstall_transaction.truncate(uninstall_notification);
        let mut script = format!(
            "$ErrorActionPreference = 'Stop'\n$base = [Microsoft.Win32.Registry]::CurrentUser\n$suffix = '{suffix}'\n$environmentKey = '{environment_key}'\n$uninstallKey = '{uninstall_key}'\ntry {{\n  $environment = $base.CreateSubKey($environmentKey)\n  $environment.SetValue('Path', '%SystemRoot%\\system32;', [Microsoft.Win32.RegistryValueKind]::ExpandString)\n  $environment.Dispose()\n  $registration = $base.CreateSubKey($uninstallKey)\n  $registration.SetValue('InstallLocation', 'C:\\Other\\Installer')\n  $registration.SetValue('Canary', 'preserve')\n  $registration.Dispose()\n  try {{\n"
        );
        script.push_str(&transaction);
        script.push_str(
            "\n    throw 'fixture expected the foreign registration to be rejected'\n  } catch {\n    if ($_.Exception.Message -notlike '*belongs to another installation*') { throw }\n  }\n  $environment = $base.OpenSubKey($environmentKey, $false)\n  if ($environment.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames) -cne '%SystemRoot%\\system32;' -or $environment.GetValueKind('Path').ToString() -cne 'ExpandString') { throw 'fixture PATH changed' }\n  $environment.Dispose()\n  $registration = $base.OpenSubKey($uninstallKey, $false)\n  if ($registration.GetValue('InstallLocation') -cne 'C:\\Other\\Installer' -or $registration.GetValue('Canary') -cne 'preserve') { throw 'foreign registration changed' }\n  $registration.Dispose()\n  $environment = $base.OpenSubKey($environmentKey, $true)\n  $environment.SetValue('Path', 'C:\\Canary', [Microsoft.Win32.RegistryValueKind]::ExpandString)\n  $environment.Dispose()\n  $registration = $base.OpenSubKey($uninstallKey, $true)\n  $registration.SetValue('InstallLocation', 'C:\\Program Files\\AgentsSessionExplorer')\n  $registration.SetValue('Canary', 'concurrent')\n  $registration.Dispose()\n  try {\n"
        );
        script.push_str(&transaction);
        script.push_str(
            "\n    throw 'fixture expected the stale PATH snapshot to be rejected'\n  } catch {\n    if ($_.Exception.Message -notlike '*System PATH changed during installation*') { throw }\n  }\n  $environment = $base.OpenSubKey($environmentKey, $false)\n  if ($environment.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames) -cne 'C:\\Canary' -or $environment.GetValueKind('Path').ToString() -cne 'ExpandString') { throw 'concurrent PATH edit changed' }\n  $environment.Dispose()\n  $registration = $base.OpenSubKey($uninstallKey, $false)\n  if ($registration.GetValue('Canary') -cne 'concurrent') { throw 'registration changed after stale PATH refusal' }\n  $registration.Dispose()\n",
        );
        script.push_str(
            "  $environment = $base.CreateSubKey($environmentKey)\n  $environment.SetValue('Path', '%SystemRoot%\\system32;C:\\Program Files\\AgentsSessionExplorer', [Microsoft.Win32.RegistryValueKind]::ExpandString)\n  $environment.Dispose()\n  $registration = $base.CreateSubKey($uninstallKey)\n  $registration.SetValue('InstallLocation', 'C:\\Program Files\\AgentsSessionExplorer')\n  $child = $registration.CreateSubKey('Nested')\n  $child.Dispose()\n  $registration.Dispose()\n  try {\n",
        );
        script.push_str(&uninstall_transaction);
        script.push_str(
            "\n    throw 'fixture expected a failed uninstall deletion'\n  } catch {\n    if ($_.Exception.Message -eq 'fixture expected a failed uninstall deletion') { throw }\n  }\n  $environment = $base.OpenSubKey($environmentKey, $false)\n  if ($environment.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames) -cne '%SystemRoot%\\system32;C:\\Program Files\\AgentsSessionExplorer') { throw 'uninstall failure did not restore PATH' }\n  $environment.Dispose()\n  $registration = $base.OpenSubKey($uninstallKey, $false)\n  if ($null -eq $registration -or $null -eq $registration.OpenSubKey('Nested')) { throw 'uninstall failure removed registration data' }\n  $registration.Dispose()\n} finally {\n  $base.DeleteSubKeyTree($suffix, $false)\n}\n",
        );
        let fixture_dir = scratch();
        fs::create_dir_all(&fixture_dir)
            .expect("create isolated registry fixture script directory");
        let script_path = fixture_dir.join("registry-fixture.ps1");
        fs::write(&script_path, script).expect("write isolated registry fixture script");
        let output = Command::new("powershell.exe")
            .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-File"])
            .arg(&script_path)
            .output();
        let cleanup = fs::remove_dir_all(&fixture_dir);
        let output = output.expect("PowerShell fixture starts");
        cleanup.expect("remove isolated registry fixture script");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[cfg(windows)]
    #[test]
    fn denied_registry_path_write_preserves_the_existing_state() {
        let suffix = format!(
            "ASE-Installer-Denied-Test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        );
        let environment_key = format!("Software\\{suffix}\\Environment");
        let uninstall_key = format!("Software\\{suffix}\\Uninstall");
        let root = Path::new("C:\\Program Files\\AgentsSessionExplorer");
        let change = PlannedPathChange {
            before: path::PathValue {
                value: "%SystemRoot%\\system32;".to_owned(),
                expandable: true,
            },
            after: path::PathValue {
                value: "%SystemRoot%\\system32;C:\\Program Files\\AgentsSessionExplorer".to_owned(),
                expandable: true,
            },
            path_added: true,
        };
        let mut transaction = registry_script("install", root, &change)
            .replace(
                "[Microsoft.Win32.Registry]::LocalMachine",
                "[Microsoft.Win32.Registry]::CurrentUser",
            )
            .replace(
                "SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment",
                &environment_key,
            )
            .replace(
                "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\AgentsSessionExplorer",
                &uninstall_key,
            );
        let notification = transaction
            .find("\ntry { $signature")
            .expect("environment notification section");
        transaction.truncate(notification);
        let mut script = format!(
            "$ErrorActionPreference = 'Stop'\n$base = [Microsoft.Win32.Registry]::CurrentUser\n$suffix = '{suffix}'\n$environmentKey = '{environment_key}'\n$uninstallKey = '{uninstall_key}'\n$originalAcl = $null\n$aclChanged = $false\ntry {{\n  $environment = $base.CreateSubKey($environmentKey)\n  $environment.SetValue('Path', '%SystemRoot%\\system32;', [Microsoft.Win32.RegistryValueKind]::ExpandString)\n  $originalAcl = $environment.GetAccessControl()\n  $registration = $base.CreateSubKey($uninstallKey)\n  $registration.SetValue('InstallLocation', 'C:\\Program Files\\AgentsSessionExplorer')\n  $registration.SetValue('Canary', 'preserve')\n  $registration.Dispose()\n  $identity = [System.Security.Principal.WindowsIdentity]::GetCurrent().User\n  $rule = [System.Security.AccessControl.RegistryAccessRule]::new($identity, [System.Security.AccessControl.RegistryRights]::SetValue, [System.Security.AccessControl.AccessControlType]::Deny)\n  $acl = $environment.GetAccessControl()\n  $acl.AddAccessRule($rule)\n  $environment.SetAccessControl($acl)\n  $aclChanged = $true\n  $environment.Dispose()\n"
        );
        script.push_str("  try {\n");
        script.push_str(&transaction);
        script.push_str(
            "\n    throw 'fixture unexpectedly accepted a denied registry write'\n  } catch {\n    if ($_.Exception.Message -eq 'fixture unexpectedly accepted a denied registry write') { throw }\n    if ($_.Exception.Message -notmatch '(?i)(access|denied|unauthorized|cannot open system environment registry key)') { throw }\n  }\n  $restore = $base.OpenSubKey($environmentKey, [Microsoft.Win32.RegistryKeyPermissionCheck]::ReadWriteSubTree, [System.Security.AccessControl.RegistryRights]::ChangePermissions)\n  $restore.SetAccessControl($originalAcl)\n  $aclChanged = $false\n  $restore.Dispose()\n  $environment = $base.OpenSubKey($environmentKey, $false)\n  if ($environment.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames) -cne '%SystemRoot%\\system32;' -or $environment.GetValueKind('Path').ToString() -cne 'ExpandString') { throw 'denied write changed PATH' }\n  $environment.Dispose()\n  $registration = $base.OpenSubKey($uninstallKey, $false)\n  if ($registration.GetValue('Canary') -cne 'preserve' -or $registration.GetValueNames() -contains 'DisplayVersion') { throw 'denied write changed registration' }\n  $registration.Dispose()\n} finally {\n  try {\n    if ($aclChanged) {\n      $restore = $base.OpenSubKey($environmentKey, [Microsoft.Win32.RegistryKeyPermissionCheck]::ReadWriteSubTree, [System.Security.AccessControl.RegistryRights]::ChangePermissions)\n      $restore.SetAccessControl($originalAcl)\n      $restore.Dispose()\n    }\n  } finally {\n    $base.DeleteSubKeyTree($suffix, $false)\n  }\n}\n",
        );
        let fixture_dir = scratch();
        fs::create_dir_all(&fixture_dir).expect("create isolated registry ACL fixture directory");
        let script_path = fixture_dir.join("denied-registry-fixture.ps1");
        fs::write(&script_path, script).expect("write isolated registry ACL fixture");
        let output = Command::new("powershell.exe")
            .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-File"])
            .arg(&script_path)
            .output();
        let cleanup = fs::remove_dir_all(&fixture_dir);
        let output = output.expect("PowerShell ACL fixture starts");
        cleanup.expect("remove isolated registry ACL fixture");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[cfg(windows)]
    #[test]
    fn locked_installer_file_keeps_the_install_tree_recoverable() {
        use std::os::windows::fs::OpenOptionsExt;

        let base = scratch();
        let root = base.join("install");
        let backup = base.join("uninstall");
        fs::create_dir_all(&root).expect("create isolated install tree");
        let installer = root.join("ase-installer.exe");
        fs::write(&installer, b"locked installer canary").expect("write installer canary");
        let handle = fs::OpenOptions::new()
            .read(true)
            .share_mode(0x0000_0001)
            .open(&installer)
            .expect("open installer without delete sharing");

        if fs::rename(&root, &backup).is_err() {
            assert!(
                installer.exists(),
                "rename failure must leave the installation intact"
            );
            assert!(!backup.exists());
            drop(handle);
            fs::remove_dir_all(base).expect("clean locked-file fixture");
            return;
        }
        assert!(
            fs::remove_dir_all(&backup).is_err(),
            "the locked installer must block cleanup"
        );
        assert_eq!(
            fs::read(backup.join("ase-installer.exe")).expect("locked installer remains"),
            b"locked installer canary"
        );
        fs::rename(&backup, &root).expect("restore installation after locked-file cleanup failure");
        drop(handle);
        assert_eq!(
            fs::read(root.join("ase-installer.exe")).expect("restored installer"),
            b"locked installer canary"
        );
        fs::remove_dir_all(base).expect("clean locked-file fixture");
    }
    #[cfg(windows)]
    #[test]
    fn generated_powershell_scripts_parse_without_execution() {
        let root = Path::new("C:\\Program Files\\AgentsSessionExplorer");
        let change = PlannedPathChange {
            before: path::PathValue { value: "%SystemRoot%\\system32;".to_owned(), expandable: true },
            after: path::PathValue { value: "%SystemRoot%\\system32;C:\\Program Files\\AgentsSessionExplorer".to_owned(), expandable: true },
            path_added: true,
        };
        for source in [
            query_script().to_owned(),
            secure_stage_script(Path::new("C:\\Program Files\\stage")),
            registry_script("install", root, &change),
            registry_script("uninstall", root, &change),
        ] {
            let source = base64_encode(source.as_bytes());
            let wrapper = format!(
                "$s=[Text.Encoding]::UTF8.GetString([Convert]::FromBase64String('{source}'));$t=$null;$e=$null;[System.Management.Automation.Language.Parser]::ParseInput($s,[ref]$t,[ref]$e)>$null;if($e.Count){{$e|ForEach-Object{{Write-Error $_}};exit 1}}"
            );
            let encoded = base64_encode(&wrapper.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>());
            let output = Command::new("powershell.exe")
                .args(["-NoLogo", "-NoProfile", "-EncodedCommand", &encoded])
                .output()
                .expect("PowerShell parser starts");
            assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        }
    }
}
