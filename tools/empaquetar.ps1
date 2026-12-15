# Genera el instalador firmado para compartir Duckint: target\instalador\Duckint-<versión>-instalador.exe
# Uso:  .\tools\empaquetar.ps1
#       .\tools\empaquetar.ps1 -Nombre DuckintPrueba   (se instala aparte, sin tocar el Duckint real)
# Requiere Inno Setup 6 y signtool (Windows SDK). Sin -Huella firma con un certificado autofirmado
# que crea la primera vez: Windows lo muestra como editor desconocido en otros PCs.
param([string]$Nombre = 'Duckint', [string]$Huella)
$ErrorActionPreference = 'Stop'
$repo = Split-Path $PSScriptRoot -Parent
$out = Join-Path $repo 'target\instalador'
$version = [regex]::Match((Get-Content "$repo\Cargo.toml" -Raw), '(?m)^version = "([^"]+)"').Groups[1].Value

$iscc = "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe", "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe" |
    Where-Object { Test-Path $_ } | Select-Object -First 1
$signtool = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\signtool.exe" | Select-Object -Last 1
if (-not $iscc) { throw 'Falta Inno Setup: winget install JRSoftware.InnoSetup' }
if (-not $signtool) { throw 'Falta signtool (Windows SDK)' }

if (-not $Huella) {
    $cert = Get-ChildItem Cert:\CurrentUser\My -CodeSigningCert |
        Where-Object { $_.Subject -eq 'CN=Duckint' -and $_.NotAfter -gt (Get-Date) } | Select-Object -First 1
    if (-not $cert) {
        $cert = New-SelfSignedCertificate -Type CodeSigningCert -Subject 'CN=Duckint' -CertStoreLocation Cert:\CurrentUser\My `
            -KeyAlgorithm RSA -KeyLength 3072 -HashAlgorithm SHA256 -KeyExportPolicy NonExportable -NotAfter (Get-Date).AddYears(3)
    }
    $Huella = $cert.Thumbprint
}

# crt-static: no depende de VCRUNTIME140.dll, que falta en un Windows limpio.
# remap-path-prefix: saca del exe las rutas con el nombre de usuario de este PC.
$env:CARGO_ENCODED_RUSTFLAGS = @('-Ctarget-feature=+crt-static', "--remap-path-prefix=$env:USERPROFILE\.cargo=cargo",
    "--remap-path-prefix=$repo=duckint") -join [char]0x1f
$ErrorActionPreference = 'Continue'   # cargo y signtool escriben en stderr
Push-Location $repo
try {
    cargo build --release --locked --target-dir "$repo\target\dist"
    if ($LASTEXITCODE -ne 0) { throw 'cargo build falló' }
    $exe = "$repo\target\dist\release\Duckint.exe"
    $firma = "sign /sha1 $Huella /fd SHA256 /tr http://timestamp.digicert.com /td SHA256 /d Duckint"
    & $signtool.FullName ($firma -split ' ') $exe
    if ($LASTEXITCODE -ne 0) { throw 'no se pudo firmar el exe' }
    & $iscc /Qp "/Sfirma=`$q$($signtool.FullName)`$q $firma `$f" "/DApp=$Nombre" "/DVersion=$version" "/DExe=$exe" "/DOut=$out" "$PSScriptRoot\duckint.iss"
    if ($LASTEXITCODE -ne 0) { throw 'Inno Setup falló' }
} finally { Pop-Location; Remove-Item Env:CARGO_ENCODED_RUSTFLAGS }
Get-Item "$out\$Nombre-$version-instalador.exe" | Select-Object FullName, Length
