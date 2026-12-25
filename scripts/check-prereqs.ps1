# Controlla in sola lettura la parte Windows dell'ambiente della Fase 0.
# Non installa nulla, non richiede privilegi e non avvia WSL.
# Uscita: 0 = tutto presente, 1 = manca qualcosa.
#
# Il file resta in ASCII: Windows PowerShell 5.1 legge male gli accenti
# nei file UTF-8 senza BOM.

$ErrorActionPreference = 'Stop'
$script:errori = 0

function Write-Ok([string]$Testo) { Write-Output "[ OK ]     $Testo" }
function Write-Avviso([string]$Testo) { Write-Output "[AVVISO]   $Testo" }
function Write-Manca([string]$Testo) {
    Write-Output "[MANCA]    $Testo"
    $script:errori++
}

Write-Output '== Windows =='
$os = Get-CimInstance Win32_OperatingSystem
$descrizione = "$($os.Caption), build $($os.BuildNumber)"
if ([int]$os.BuildNumber -ge 19041) {
    Write-Ok $descrizione
} else {
    Write-Manca "Windows 10 build 19041 o successiva (trovato: $descrizione)"
}
if ($env:PROCESSOR_ARCHITECTURE -eq 'AMD64') {
    Write-Ok 'architettura x86-64'
} else {
    Write-Manca "architettura x86-64 (trovata: $env:PROCESSOR_ARCHITECTURE)"
}
if ((Get-CimInstance Win32_ComputerSystem).HypervisorPresent) {
    Write-Ok 'virtualizzazione attiva'
} else {
    Write-Avviso 'hypervisor non rilevato: e'' normale se WSL non e'' ancora installato'
}

Write-Output ''
Write-Output '== WSL =='
# Si legge il registro invece di chiamare wsl.exe: se WSL manca, wsl.exe
# puo' proporre l'installazione. Il bit 0x8 di Flags indica WSL2.
$chiave = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Lxss'
$distribuzioni = @()
if (Test-Path $chiave) {
    $distribuzioni = @(Get-ChildItem $chiave | Get-ItemProperty |
        Where-Object { $_.PSObject.Properties['DistributionName'] })
}
foreach ($d in $distribuzioni) {
    $versione = if ($d.Flags -band 8) { 2 } else { 1 }
    Write-Output "           trovata: $($d.DistributionName) (WSL$versione)"
}
$ubuntu = @($distribuzioni | Where-Object { $_.DistributionName -eq 'Ubuntu-24.04' })
if ($ubuntu.Count -eq 0) {
    Write-Manca 'distribuzione Ubuntu-24.04'
} elseif ($ubuntu[0].Flags -band 8) {
    Write-Ok 'Ubuntu-24.04 su WSL2'
} else {
    Write-Manca 'Ubuntu-24.04 usa WSL1: serve WSL2'
}

Write-Output ''
Write-Output '== Visual Studio Code =='
if (Get-Command code -ErrorAction SilentlyContinue) {
    Write-Ok "VS Code $(@(code --version)[0])"
    if (@(code --list-extensions) -contains 'ms-vscode-remote.remote-wsl') {
        Write-Ok 'estensione WSL (ms-vscode-remote.remote-wsl)'
    } else {
        Write-Manca 'estensione WSL (ms-vscode-remote.remote-wsl)'
    }
} else {
    Write-Manca 'VS Code, oppure il comando code non e'' nel PATH'
}

Write-Output ''
if ($script:errori -gt 0) {
    Write-Output "Esito: parte Windows incompleta. Mancanze: $($script:errori). Vedi docs/development/ambiente-windows-wsl.md"
    exit 1
}
Write-Output 'Esito: parte Windows pronta.'
