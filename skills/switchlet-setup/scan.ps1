# Lists the devices in the home network for switchlet-setup. Reads only: ping, names, MACs, a few ports. No logins.
#   -HomeNetwork : the user confirmed that this is their own network, although Windows marks it as public
#   -Targets     : look only at these addresses instead of the whole network
param([switch]$HomeNetwork, [string[]]$Targets)
$ErrorActionPreference = 'Stop'

$route = Get-NetRoute -DestinationPrefix '0.0.0.0/0' -AddressFamily IPv4 -ErrorAction SilentlyContinue |
    Where-Object { (Get-NetAdapter -InterfaceIndex $_.InterfaceIndex -Physical -ErrorAction SilentlyContinue).Status -eq 'Up' } |
    Sort-Object { $_.RouteMetric + $_.InterfaceMetric } | Select-Object -First 1
if (-not $route) { 'No network'; exit 1 }
$own = Get-NetIPAddress -InterfaceIndex $route.InterfaceIndex -AddressFamily IPv4 | Select-Object -First 1
$private = '^(10\.|192\.168\.|172\.(1[6-9]|2\d|3[01])\.)'
if ($own.IPAddress -notmatch $private) { 'Not a private network'; exit 1 }
$network = Get-NetConnectionProfile -InterfaceIndex $route.InterfaceIndex
if ($network.NetworkCategory -eq 'Public' -and -not $HomeNetwork) {
    'Windows marks this network as public. Ask the user whether it is their own. Only after a yes: -HomeNetwork'
    exit 2
}

# At most the 254 neighbours of this PC, also in a bigger network
$base = $own.IPAddress -replace '\.\d+$', ''
if ($Targets) { $list = $Targets | Where-Object { $_ -match "^$([regex]::Escape($base))\.\d{1,3}$" } } else { $list = 1..254 | ForEach-Object { "$base.$_" } }

$pings = foreach ($ip in $list) {
    $ping = New-Object Net.NetworkInformation.Ping
    [pscustomobject]@{ Ip = $ip; Task = $ping.SendPingAsync($ip, 1500) }
}
try { [void][Threading.Tasks.Task]::WaitAll(@($pings.Task), 5000) } catch { }
$ttl = @{}
foreach ($p in $pings) { if ($p.Task.Status -eq 'RanToCompletion' -and $p.Task.Result.Status -eq 'Success') { $ttl[$p.Ip] = $p.Task.Result.Options.Ttl } }

# Some devices do not answer a ping, but Windows still learned their MAC just now
$mac = @{}
Get-NetNeighbor -InterfaceIndex $route.InterfaceIndex -AddressFamily IPv4 -ErrorAction SilentlyContinue |
    Where-Object { ($ttl.ContainsKey($_.IPAddress) -or $_.State -in 'Reachable', 'Delay', 'Probe', 'Permanent') -and $_.LinkLayerAddress -notmatch '^(00-){5}00$|^FF-' } |
    ForEach-Object { $mac[$_.IPAddress] = $_.LinkLayerAddress }
$found = $list | Where-Object { $_ -ne $own.IPAddress -and ($ttl.ContainsKey($_) -or $mac.ContainsKey($_)) }

$ports = 22, 135, 445, 548, 631, 3000, 3001, 3389, 5000, 5001, 7000, 8008, 8009, 9100
$jobs = foreach ($ip in $found) {
    $tcp = foreach ($port in $ports) { $c = New-Object Net.Sockets.TcpClient; [pscustomobject]@{ Port = $port; Client = $c; Task = $c.ConnectAsync($ip, $port) } }
    [pscustomobject]@{ Ip = $ip; Name = [Net.Dns]::GetHostEntryAsync($ip); Tcp = $tcp }
}
if ($jobs) { Start-Sleep -Seconds 3 }

$jobs | ForEach-Object {
    $name = if ($_.Name.Status -eq 'RanToCompletion') { $_.Name.Result.HostName -replace "^$([regex]::Escape($_.Ip))$", "" } else { '' }
    $m = $mac[$_.Ip]
    [pscustomobject]@{
        ip     = $_.Ip
        # Names come from the devices: keep only harmless characters
        name   = ($name -replace '[^A-Za-z0-9._-]', '') -replace '^(.{40}).+', '$1'
        mac    = $m
        random = [bool]($m -match '^.[26AE]')
        router = $_.Ip -eq $route.NextHop
        ttl    = $ttl[$_.Ip]
        ports  = @($_.Tcp | Where-Object { $_.Task.Status -eq 'RanToCompletion' } | ForEach-Object Port) -join ' '
    }
} | Format-Table -AutoSize | Out-String -Width 160
$jobs | ForEach-Object { $_.Tcp.Client | ForEach-Object { $_.Close() } }
exit 0
