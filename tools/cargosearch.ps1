param([string]$List)
$names = $List -split ','
foreach ($n in $names) {
  $out = cargo search $n --limit 1 2>$null | Select-Object -First 1
  if ($out) { Write-Output $out } else { Write-Output "$n => (err/notfound)" }
}
