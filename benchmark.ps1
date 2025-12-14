# Benchmark script for blitz server
# Assumes wrk is installed or available in PATH

# Generate 1GB test file
$testFile = "test_1gb.dat"
if (-not (Test-Path $testFile)) {
    Write-Host "Generating 1GB test file..."
    $buffer = New-Object byte[] (1024 * 1024)  # 1MB buffer
    for ($i = 0; $i -lt 1024; $i++) { $buffer[$i % 256] = $i % 256 }  # Fill with pattern
    $stream = [System.IO.File]::OpenWrite($testFile)
    for ($i = 0; $i -lt 1024; $i++) { $stream.Write($buffer, 0, $buffer.Length) }
    $stream.Close()
    Write-Host "Test file generated."
}

# Start server in background
$serverProcess = Start-Process -FilePath ".\target\release\blitz.exe" -NoNewWindow -PassThru

# Wait for server to start
Start-Sleep -Seconds 2

# Run wrk benchmark
$wrkCommand = "wrk -t12 -c400 -d30s http://localhost:8080/$testFile"
Write-Host "Running benchmark: $wrkCommand"
try {
    $result = Invoke-Expression $wrkCommand
    Write-Host $result
} catch {
    Write-Host "wrk not found. Install wrk from https://github.com/wg/wrk"
    # Fallback with curl
    Write-Host "Fallback test with curl:"
    Measure-Command { curl -o nul http://localhost:8080/$testFile } | Select-Object TotalSeconds
}

# Stop server
Stop-Process -Id $serverProcess.Id -Force
Write-Host "Benchmark complete."
