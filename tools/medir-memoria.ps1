# Mide la memoria de Duckint y de Brave durante el uso real y la guarda en un CSV.
#
# Suma la memoria privada (la del Administrador de tareas) de cada navegador con todos sus
# procesos hijos: en Duckint son los msedgewebview2.exe que lanza WebView2.
#
# Uso:   powershell -ExecutionPolicy Bypass -File tools\medir-memoria.ps1
#        (opcional) -Minutos 5 -Archivo C:\ruta\memoria.csv
# Se detiene con Ctrl+C. Al final (o en cualquier momento) muestra el resumen con:
#        powershell -ExecutionPolicy Bypass -File tools\medir-memoria.ps1 -Resumen
param(
    [int]$Minutos = 5,
    [string]$Archivo = "$env:USERPROFILE\Documents\duckint-memoria.csv",
    [switch]$Resumen
)

$navegadores = @{ 'Duckint' = 'Duckint.exe'; 'Brave' = 'brave.exe' }

function Medir {
    $procs = Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId, Name
    $mem = @{}
    Get-CimInstance Win32_PerfFormattedData_PerfProc_Process |
        ForEach-Object { $mem[[int]$_.IDProcess] = [int64]$_.WorkingSetPrivate }
    $hijos = @{}
    foreach ($p in $procs) {
        if (-not $hijos.ContainsKey([int]$p.ParentProcessId)) { $hijos[[int]$p.ParentProcessId] = @() }
        $hijos[[int]$p.ParentProcessId] += [int]$p.ProcessId
    }
    $ahora = Get-Date -Format 'yyyy-MM-dd HH:mm'
    foreach ($nombre in $navegadores.Keys) {
        $exe = $navegadores[$nombre]
        $todos = @{}
        $raices = $procs | Where-Object { $_.Name -ieq $exe } | ForEach-Object { [int]$_.ProcessId }
        $cola = [System.Collections.Generic.Queue[int]]::new()
        foreach ($r in $raices) { $cola.Enqueue($r) }
        while ($cola.Count) {
            $id = $cola.Dequeue()
            if ($todos.ContainsKey($id)) { continue }
            $todos[$id] = $true
            if ($hijos.ContainsKey($id)) { foreach ($h in $hijos[$id]) { $cola.Enqueue($h) } }
        }
        if (-not $todos.Count) { continue } # ese navegador no está abierto
        $bytes = ($todos.Keys | ForEach-Object { $mem[$_] } | Measure-Object -Sum).Sum
        [pscustomobject]@{
            Fecha      = $ahora
            Navegador  = $nombre
            MB         = [math]::Round($bytes / 1MB)
            Procesos   = $todos.Count
            RamLibreMB = [math]::Round((Get-CimInstance Win32_OperatingSystem).FreePhysicalMemory / 1KB)
        }
    }
}

if ($Resumen) {
    if (-not (Test-Path $Archivo)) { Write-Host "Todavía no hay mediciones en $Archivo"; exit }
    Import-Csv $Archivo | Group-Object Navegador | ForEach-Object {
        $mb = $_.Group | ForEach-Object { [int]$_.MB }
        $s = $mb | Measure-Object -Average -Maximum -Minimum
        [pscustomobject]@{
            Navegador    = $_.Name
            Mediciones   = $s.Count
            'Promedio MB' = [math]::Round($s.Average)
            'Mínimo MB'  = $s.Minimum
            'Máximo MB'  = $s.Maximum
        }
    } | Format-Table -AutoSize
    exit
}

Write-Host "Midiendo cada $Minutos min en $Archivo (Ctrl+C para terminar)..."
while ($true) {
    $filas = @(Medir)
    if ($filas.Count) {
        $filas | Export-Csv $Archivo -Append -NoTypeInformation -Encoding UTF8
        $filas | ForEach-Object { Write-Host ("{0}  {1,-8} {2,6} MB  ({3} procesos)" -f $_.Fecha, $_.Navegador, $_.MB, $_.Procesos) }
    } else {
        Write-Host "$(Get-Date -Format HH:mm)  ni Duckint ni Brave están abiertos"
    }
    Start-Sleep -Seconds ($Minutos * 60)
}
