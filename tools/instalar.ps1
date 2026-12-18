# Compila Duckint en release y lo instala en %LOCALAPPDATA%\Programs\Duckint:
# copia el exe, lo registra como navegador (HKCU, sin admin) y reapunta los accesos directos.
# Uso:  .\tools\instalar.ps1            (compila e instala)
#       .\tools\instalar.ps1 -SinBuild  (instala el exe ya compilado)
param([switch]$SinBuild)
$ErrorActionPreference = 'Stop'
$repo = Split-Path $PSScriptRoot -Parent
$destDir = Join-Path $env:LOCALAPPDATA 'Programs\Duckint'
$exe = Join-Path $destDir 'Duckint.exe'

if (-not $SinBuild) {
    Push-Location $repo
    # cargo escribe su progreso en stderr; con 'Stop' PowerShell 5.1 lo trataría como error.
    $ErrorActionPreference = 'Continue'
    try { cargo build --release; if ($LASTEXITCODE -ne 0) { throw 'cargo build falló' } } finally { Pop-Location }
    $ErrorActionPreference = 'Stop'
}
$src = Join-Path $repo 'target\release\Duckint.exe'
if (-not (Test-Path $src)) { throw "No existe $src" }

New-Item -ItemType Directory -Force $destDir | Out-Null
Get-ChildItem $destDir -Filter 'Duckint.exe.old*' | ForEach-Object { try { Remove-Item $_.FullName -Force } catch {} }
if (Test-Path $exe) {
    # Si Duckint está abierto el exe está bloqueado para escribir, pero se puede renombrar.
    Rename-Item $exe ("Duckint.exe.old-" + (Get-Date -Format 'yyyyMMddHHmmss'))
}
Copy-Item $src $exe

function Set-Reg($k, $n, $v) {
    $p = "HKCU:\$k"
    if (-not (Test-Path $p)) { New-Item $p -Force | Out-Null }
    if ($n) { Set-ItemProperty $p -Name $n -Value $v } else { Set-Item $p -Value $v }
}
foreach ($pair in @(@('DuckintURL', 'Duckint URL'), @('DuckintHTML', 'Documento HTML de Duckint'))) {
    $b = "Software\Classes\$($pair[0])"
    Set-Reg $b $null $pair[1]; Set-Reg $b 'FriendlyTypeName' $pair[1]
    Set-Reg "$b\Application" 'ApplicationName' 'Duckint'; Set-Reg "$b\Application" 'ApplicationIcon' "$exe,0"
    Set-Reg "$b\DefaultIcon" $null "$exe,0"; Set-Reg "$b\shell\open\command" $null "`"$exe`" `"%1`""
}
$c = 'Software\Clients\StartMenuInternet\Duckint'
Set-Reg $c $null 'Duckint'; Set-Reg "$c\DefaultIcon" $null "$exe,0"; Set-Reg "$c\shell\open\command" $null "`"$exe`""
$caps = "$c\Capabilities"
Set-Reg $caps 'ApplicationName' 'Duckint'; Set-Reg $caps 'ApplicationIcon' "$exe,0"
Set-Reg $caps 'ApplicationDescription' 'Navegador liviano sobre WebView2'
Set-Reg "$caps\StartMenu" 'StartMenuInternet' 'Duckint'
'http', 'https' | ForEach-Object { Set-Reg "$caps\URLAssociations" $_ 'DuckintURL' }
'.htm', '.html', '.xhtml', '.svg' | ForEach-Object { Set-Reg "$caps\FileAssociations" $_ 'DuckintHTML' }
Set-Reg 'Software\RegisteredApplications' 'Duckint' $caps

$sh = New-Object -ComObject WScript.Shell
$links = @(
    (Join-Path ([Environment]::GetFolderPath('Desktop')) 'Duckint.lnk'),
    (Join-Path ([Environment]::GetFolderPath('Programs')) 'Duckint.lnk')
)
# Ancla de la barra de tareas: solo si existe (anclar es decisión del usuario). Si apunta a target\release,
# abrir desde ahí bloquea el exe y el próximo cargo build falla con "Access is denied".
$pin = Join-Path $env:APPDATA 'Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar\Duckint.lnk'
if (Test-Path $pin) { $links += $pin }
foreach ($l in $links) {
    $s = $sh.CreateShortcut($l)
    $s.TargetPath = $exe; $s.WorkingDirectory = $destDir; $s.IconLocation = "$exe,0"
    $s.Save()
}
# Windows guarda en caché el ícono del exe: sin esto, los accesos directos (sobre todo el del menú Inicio)
# siguen mostrando el ícono viejo después de cambiar assets/duckint.ico.
Add-Type -Namespace Duckint -Name Shell -MemberDefinition '[DllImport("shell32.dll")] public static extern void SHChangeNotify(int e, uint f, System.IntPtr a, System.IntPtr b);'
[Duckint.Shell]::SHChangeNotify(0x08000000, 0, [IntPtr]::Zero, [IntPtr]::Zero)  # SHCNE_ASSOCCHANGED
& "$env:SystemRoot\System32\ie4uinit.exe" -show
Write-Host "Duckint instalado en $exe"
if (Get-Process Duckint -ErrorAction SilentlyContinue) { Write-Host 'Duckint está abierto: ciérralo y ábrelo para usar la versión nueva.' }
