# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

param([ValidateSet('probe','recognize','synthesize')][string]$Mode,[string]$Root)
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false)
Add-Type -AssemblyName System.Speech
function EnglishRecognizer {
    $installed = [System.Speech.Recognition.SpeechRecognitionEngine]::InstalledRecognizers()
    $english = $installed | Where-Object { $_.Culture.TwoLetterISOLanguageName -eq 'en' } | Select-Object -First 1
    if (-not $english) { throw 'No installed English Windows speech recognizer. Install an English Speech language component in Windows Settings.' }
    return $english
}
if ($Mode -eq 'probe') {
    $synth = New-Object System.Speech.Synthesis.SpeechSynthesizer
    try {
        $voice = $synth.GetInstalledVoices() | Where-Object { $_.Enabled -and $_.VoiceInfo.Culture.TwoLetterISOLanguageName -eq 'en' } | Select-Object -First 1
        if ($voice) { Write-Output ('English voice: ' + $voice.VoiceInfo.Name) } else { Write-Output 'English voice unavailable' }
        try { Write-Output ('English recognition: ' + (EnglishRecognizer).Name) } catch { Write-Output 'English recognition unavailable: install or repair Windows English Speech component' }
    } finally { $synth.Dispose() }
    exit 0
}
if ($Mode -eq 'recognize') {
    $recognizer = New-Object System.Speech.Recognition.SpeechRecognitionEngine((EnglishRecognizer))
    try {
        $recognizer.LoadGrammar((New-Object System.Speech.Recognition.DictationGrammar))
        $recognizer.SetInputToWaveFile((Join-Path $Root 'input.wav'))
        $result = $recognizer.Recognize()
        if ($result -and $result.Confidence -ge 0.55) { Write-Output $result.Text }
    } finally { $recognizer.Dispose() }
    exit 0
}
$text = [Console]::In.ReadToEnd()
if ($text.Length -gt 512) { throw 'Speech reply exceeds limit' }
$synth = New-Object System.Speech.Synthesis.SpeechSynthesizer
$events = New-Object System.Collections.Generic.List[string]
$source = 'romevi-viseme'
try {
    $voice = $synth.GetInstalledVoices() | Where-Object { $_.Enabled -and $_.VoiceInfo.Culture.TwoLetterISOLanguageName -eq 'en' } | Select-Object -First 1
    if (-not $voice) { throw 'No installed English Windows voice' }
    $synth.SelectVoice($voice.VoiceInfo.Name)
    $format = New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo(48000,[System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen,[System.Speech.AudioFormat.AudioChannel]::Mono)
    $synth.SetOutputToWaveFile((Join-Path $Root 'output.wav'),$format)
    Register-ObjectEvent -InputObject $synth -EventName VisemeReached -SourceIdentifier $source | Out-Null
    $prompt = $synth.SpeakAsync($text)
    do {
        Start-Sleep -Milliseconds 5
        foreach ($event in @(Get-Event -SourceIdentifier $source -ErrorAction SilentlyContinue)) {
            $v = $event.SourceEventArgs
            $events.Add(('{0},{1},{2},{3}' -f [long]$v.AudioPosition.TotalMilliseconds,[long]$v.Duration.TotalMilliseconds,$v.Viseme,$v.NextViseme))
            Remove-Event -EventIdentifier $event.EventIdentifier
        }
    } while (-not $prompt.IsCompleted)
    foreach ($event in @(Get-Event -SourceIdentifier $source -ErrorAction SilentlyContinue)) {
        $v = $event.SourceEventArgs
        $events.Add(('{0},{1},{2},{3}' -f [long]$v.AudioPosition.TotalMilliseconds,[long]$v.Duration.TotalMilliseconds,$v.Viseme,$v.NextViseme))
        Remove-Event -EventIdentifier $event.EventIdentifier
    }
    $synth.SetOutputToNull()
    [IO.File]::WriteAllLines((Join-Path $Root 'visemes.txt'),$events)
} finally {
    Unregister-Event -SourceIdentifier $source -ErrorAction SilentlyContinue
    $synth.Dispose()
}
