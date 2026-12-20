# Publica lo que está en el main local, de una vez: pruebas, push, espera a que GitHub compile, firma y publica.
# La clave sigue solo en este PC (ver firmar-release.ps1): por eso esto corre aquí y no en Actions.
# Uso:  .\tools\publicar.ps1           todo, sin preguntar
#       .\tools\publicar.ps1 -Ensayo   con lo que ya está en GitHub: ni sube ni publica nada
param([switch]$Ensayo)
$ErrorActionPreference = 'Stop'
$repo = Split-Path $PSScriptRoot -Parent
$gh = 'patfloresa/Duckint'

function Invoke-Native([string]$Exe, [string[]]$Params) {
    # git y cargo escriben su progreso en stderr; con 'Stop' PowerShell 5.1 lo trataría como error.
    $ErrorActionPreference = 'Continue'
    & $Exe @Params
    if ($LASTEXITCODE -ne 0) { throw "falló: $Exe $($Params -join ' ')" }
}

Push-Location $repo
try {
    if ((Invoke-Native git @('branch', '--show-current')) -ne 'main') { throw 'Hay que estar en main.' }
    $commit = Invoke-Native git @('rev-parse', 'HEAD')
    $tag = "build-$(Invoke-Native git @('log', '-1', '--format=%ct', $commit))"

    if ($Ensayo) {
        Invoke-Native git @('fetch', '--quiet', 'origin', 'main')
        if ((Invoke-Native git @('rev-parse', 'origin/main')) -ne $commit) { throw 'Ensayo: hay commits sin subir.' }
    } else {
        # Se prueba lo mismo que se publica: con cambios sin commit, las pruebas serían de otro código.
        if (Invoke-Native git @('status', '--porcelain')) { throw 'Hay cambios sin commit.' }
        Invoke-Native cargo @('test', '--locked')
        Invoke-Native git @('push', 'origin', 'main')
    }

    # La compilación tarda unos segundos en aparecer. Si el push solo toca .md, no hay (paths-ignore).
    $run = $null
    for ($i = 0; $i -lt 12 -and -not $run; $i++) {
        if ($i) { Start-Sleep -Seconds 5 }
        $run = Invoke-Native gh @('run', 'list', '-R', $gh, '--workflow', 'release.yml', '--commit', $commit, '--limit', '1', '--json', 'databaseId', '--jq', '.[].databaseId')
    }
    if (-not $run) { Write-Host 'GitHub no está compilando este commit (¿solo cambió documentación?). No hay nada que publicar.'; return }
    Write-Host "Esperando a que GitHub compile $tag (unos 4 minutos)..."
    Invoke-Native gh @('run', 'watch', "$run", '-R', $gh, '--exit-status', '--interval', '10') | Out-Null

    & "$PSScriptRoot\firmar-release.ps1" -Tag $tag -SinPreguntar -Ensayo:$Ensayo
    if (-not $Ensayo) {
        $rel = (Invoke-Native gh @('release', 'view', $tag, '-R', $gh, '--json', 'isDraft,assets,url')) -join "`n" | ConvertFrom-Json
        $names = @($rel.assets | ForEach-Object { $_.name })
        if ($rel.isDraft -or $names -notcontains 'Duckint.exe' -or $names -notcontains 'Duckint.exe.sig') { throw "$tag no quedó bien publicado: $($rel.url)" }
        Write-Host "Publicado y firmado: $($rel.url)"
    }
} finally { Pop-Location }
