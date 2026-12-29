# The pretend computer asks what to do next, does it, and says what came of it.
# It runs as the system itself, so it still answers when nothing is on the screen.
$ProgressPreference = 'SilentlyContinue'
$from = 'http://172.17.0.1:8099'
while ($true) {
    try {
        $next = Invoke-WebRequest "$from/next" -UseBasicParsing -TimeoutSec 40
        if ($next.StatusCode -eq 200) {
            $said = try { & ([scriptblock]::Create([Text.Encoding]::UTF8.GetString($next.Content))) *>&1 | Out-String -Width 300 } catch { "WRONG $_" }
            Invoke-WebRequest "$from/said" -Method Post -Body ([Text.Encoding]::UTF8.GetBytes("$said")) -UseBasicParsing | Out-Null
        }
    } catch { Start-Sleep 1 }
}
