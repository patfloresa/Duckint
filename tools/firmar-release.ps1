# Firma y publica un release de Duckint. GitHub Actions compila cada push a main y lo deja en borrador;
# las copias instaladas solo aceptan exe firmados con la clave de este PC (PUBLIC_KEY en src/update.rs),
# así que entrar a la cuenta de GitHub no basta para repartir una actualización.
# Lo normal es usar .\tools\publicar.ps1, que hace todo el camino y llama a este con -SinPreguntar.
# Uso:  .\tools\firmar-release.ps1                      firma y publica el último borrador
#       .\tools\firmar-release.ps1 -Tag build-123       uno en particular
#       .\tools\firmar-release.ps1 -Ensayo [-Tag ...]   hace todo menos subir y publicar
#       .\tools\firmar-release.ps1 -Respaldo D:\duckint-clave.pfx   copia de la clave, con contraseña
#       .\tools\firmar-release.ps1 -CrearClave          solo la primera vez
# Si se pierde la clave, las copias instaladas no aceptan más actualizaciones: habría que bajarlas a mano.
param([string]$Tag, [switch]$Ensayo, [switch]$SinPreguntar, [string]$Respaldo, [switch]$CrearClave)
$ErrorActionPreference = 'Stop'
$repo = Split-Path $PSScriptRoot -Parent
$gh = 'patfloresa/Duckint'
$sujeto = 'CN=Duckint Releases'

function Invoke-Tool([string]$Exe, [string[]]$Params) {
    $r = & $Exe @Params
    if ($LASTEXITCODE -ne 0) { throw "falló: $Exe $($Params -join ' ')" }
    $r
}

$certs = @(Get-ChildItem Cert:\CurrentUser\My | Where-Object { $_.Subject -eq $sujeto -and $_.HasPrivateKey })
if ($CrearClave) {
    if ($certs) { throw 'La clave ya existe: crear otra dejaría sin actualizaciones a las copias instaladas.' }
    $certs = @(New-SelfSignedCertificate -Type Custom -Subject $sujeto -CertStoreLocation Cert:\CurrentUser\My `
        -KeyAlgorithm ECDSA_nistP256 -CurveExport CurveName -KeyUsage DigitalSignature -HashAlgorithm SHA256 `
        -KeyExportPolicy ExportableEncrypted -NotAfter (Get-Date).AddYears(30))
}
if ($certs.Count -ne 1) { throw "Se esperaba una clave '$sujeto' en el almacén del usuario y hay $($certs.Count)." }
$cert = $certs[0]
$pub = [Security.Cryptography.X509Certificates.ECDsaCertificateExtensions]::GetECDsaPublicKey($cert)
$q = $pub.ExportParameters($false).Q
$pubHex = -join (($q.X + $q.Y) | ForEach-Object { $_.ToString('x2') })
if ($CrearClave) { Write-Host "Clave creada. PUBLIC_KEY para src\update.rs:`n$pubHex"; return }

if ($Respaldo) {
    $pass = Read-Host 'Contraseña del respaldo' -AsSecureString
    if ($pass.Length -lt 12) { throw 'Usa al menos 12 caracteres.' }
    Export-PfxCertificate -Cert $cert -FilePath $Respaldo -Password $pass -CryptoAlgorithmOption AES256_SHA256 | Out-Null
    Write-Host "Respaldo en $Respaldo. Guárdalo fuera de este PC y fuera del repo."
    return
}
if (-not (Select-String -Path "$repo\src\update.rs" -SimpleMatch $pubHex -Quiet)) { throw 'PUBLIC_KEY de src\update.rs no es la de esta clave.' }

if (-not $Tag) {
    $lista = (Invoke-Tool gh @('release', 'list', '-R', $gh, '--limit', '30', '--json', 'tagName,isDraft')) -join "`n" | ConvertFrom-Json
    $Tag = $lista | Where-Object { $_.isDraft -and $_.tagName -match '^build-\d+$' } |
        Sort-Object { [long]$_.tagName.Substring(6) } | Select-Object -Last 1 -ExpandProperty tagName
    if (-not $Tag) { Write-Host 'No hay borradores por firmar.'; return }
}
if ($Tag -notmatch '^build-\d+$') { throw "Etiqueta inválida: $Tag" }
$rel = (Invoke-Tool gh @('release', 'view', $Tag, '-R', $gh, '--json', 'tagName,isDraft,targetCommitish,name')) -join "`n" | ConvertFrom-Json
if (-not $rel.isDraft -and -not $Ensayo) { throw "$Tag ya está publicado." }

# El commit tiene que estar en el main de ESTE PC: así no se firma algo que subió otra persona.
$commit = $rel.targetCommitish
if ($commit -notmatch '^[0-9a-f]{40}$') { throw "El release no indica un commit: $commit" }
& git -C $repo merge-base --is-ancestor $commit refs/heads/main
if ($LASTEXITCODE -ne 0) { throw "El commit $commit no está en tu main local. No se firma." }
if ("build-$(Invoke-Tool git @('-C', $repo, 'log', '-1', '--format=%ct', $commit))" -ne $Tag) { throw "La etiqueta $Tag no corresponde al commit $commit." }

$tmp = Join-Path ([IO.Path]::GetTempPath()) "duckint-firma-$([guid]::NewGuid())"
New-Item -ItemType Directory $tmp | Out-Null
try {
    Invoke-Tool gh @('release', 'download', $Tag, '-R', $gh, '-p', 'Duckint.exe', '-D', $tmp) | Out-Null
    $hash = (Get-FileHash "$tmp\Duckint.exe" -Algorithm SHA256).Hash.ToLowerInvariant()
    Write-Host "`n$($rel.name)`n  commit  $(Invoke-Tool git @('-C', $repo, 'log', '-1', '--format=%h %s', $commit))`n  sha256  $hash`n"
    if (-not $Ensayo -and -not $SinPreguntar -and (Read-Host '¿Firmar y publicar? (s/n)') -ne 's') { Write-Host 'Cancelado.'; return }

    # La etiqueta va dentro de lo firmado: un exe viejo no se puede volver a publicar como si fuera nuevo.
    $msg = [Text.Encoding]::UTF8.GetBytes("Duckint`n$Tag`n$hash`n")
    $priv = [Security.Cryptography.X509Certificates.ECDsaCertificateExtensions]::GetECDsaPrivateKey($cert)
    $sha = [Security.Cryptography.HashAlgorithmName]::SHA256
    $sig = $priv.SignData($msg, $sha)
    if (-not $pub.VerifyData($msg, $sig, $sha)) { throw 'La firma no verifica.' }
    [IO.File]::WriteAllText("$tmp\Duckint.exe.sig", [Convert]::ToBase64String($sig))
    if ($Ensayo) { Write-Host "Ensayo: no se subió nada.`n  firma   $([Convert]::ToBase64String($sig))"; return }
    Invoke-Tool gh @('release', 'upload', $Tag, "$tmp\Duckint.exe.sig", '-R', $gh, '--clobber') | Out-Null
    Invoke-Tool gh @('release', 'edit', $Tag, '-R', $gh, '--draft=false', '--latest')
} finally { Remove-Item $tmp -Recurse -Force }
