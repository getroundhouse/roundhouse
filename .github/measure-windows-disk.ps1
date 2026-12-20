# The runner can stall long enough for Chrome or a worker to miss a deadline. Keep the samples out of the test
# output until the step ends, then print them even if a test failed.
param([scriptblock]$Tests)

$disk = Start-Job -ScriptBlock {
    $counters = @(
        '\PhysicalDisk(_Total)\Avg. Disk sec/Read'
        '\PhysicalDisk(_Total)\Avg. Disk sec/Write'
        '\PhysicalDisk(_Total)\Current Disk Queue Length'
    )
    Get-Counter -Counter $counters -Continuous | ForEach-Object {
        $values = foreach ($sample in $_.CounterSamples) {
            '{0}={1:F4}' -f $sample.Path.Split('\')[-1], $sample.CookedValue
        }
        '{0:O} {1}' -f $_.Timestamp.ToUniversalTime(), ($values -join ' ')
    }
}

try {
    & $Tests
    $status = $LASTEXITCODE
} finally {
    Stop-Job -Job $disk
    Write-Output '::group::Disk activity during tests (UTC)'
    Receive-Job -Job $disk -ErrorAction Continue
    Remove-Job -Job $disk
    Write-Output '::endgroup::'
}
exit $status
