# Windows x64, Windows SDK and stable Rust. Builds files only. Does not install anything.
[CmdletBinding()]
param([switch]$Offline,[switch]$PackageOnly,[switch]$Verify)
$ErrorActionPreference='Stop'
Push-Location (Split-Path -Parent $PSScriptRoot)
$previous=$env:SNIPLY_MSI_PATH
try {
$target=if ($env:CARGO_TARGET_DIR) {[IO.Path]::GetFullPath($env:CARGO_TARGET_DIR)} else {Join-Path $PWD 'target'}
$options=@('--release','--locked')
if($Offline){ $options+='--offline' }
cargo build @options --bin Sniply
if($LASTEXITCODE){throw 'Portable build failed'}
$app=Get-Item "$target/release/Sniply.exe"
$version=$app.VersionInfo.ProductVersion
if($version -notmatch '^\d+\.\d+\.\d+$'){throw 'Missing Windows version resource'}
$stage=Join-Path $target ('package-'+[guid]::NewGuid().ToString('N'))
[void][IO.Directory]::CreateDirectory($stage)
$msi=Join-Path $stage 'Sniply.msi'
$cab=Join-Path $stage 'payload.cab'
& makecab.exe /D CompressionType=MSZIP $app.FullName $cab | Out-Null
if($LASTEXITCODE){throw 'Cabinet creation failed'}
# Use the Windows Installer Automation API supplied with Windows.
function Invoke-MsiMember($object,$name,[object[]]$values=@(),$kind='InvokeMethod'){
  for($i=0;$i -lt $values.Length;$i++){ $values[$i]=$values[$i].PSObject.BaseObject }
  $object.GetType().InvokeMember($name,$kind,$null,$object,$values)
}
$installer=New-Object -ComObject WindowsInstaller.Installer
$db=Invoke-MsiMember $installer 'OpenDatabase' @([string]$msi,[int]3)
function Invoke-MsiSql([string]$sql,$record=$null){
  $view=Invoke-MsiMember $db 'OpenView' @($sql)
  if($null -eq $record){Invoke-MsiMember $view 'Execute'}else{Invoke-MsiMember $view 'Execute' @($record)}
  Invoke-MsiMember $view 'Close'
}
function New-MsiTable($name,$schema){
  $sql="CREATE TABLE [$name] ($schema)"
  Invoke-MsiSql ($sql.Replace('[',[char]96).Replace(']',[char]96))
}
function Add-MsiRow($name,[System.Collections.IDictionary]$row){
  $fields=($row.Keys|ForEach-Object {([string][char]96)+$_+[char]96}) -join ','
  $values=($row.Values|ForEach-Object {if($_ -is [string]){"'$_'"}else{"$_"}}) -join ','
  $q=[char]96
  Invoke-MsiSql "INSERT INTO $q$name$q ($fields) VALUES ($values)"
}
function Add-MsiStream($table,$key,$file){
  $rec=Invoke-MsiMember $installer 'CreateRecord' @(2)
  Invoke-MsiMember $rec 'StringData' @(1,$key) 'SetProperty'
  Invoke-MsiMember $rec 'SetStream' @(2,$file)
  $q=[char]96
  Invoke-MsiSql "INSERT INTO $q$table$q ($($q)Name$q,$($q)Data$q) VALUES (?,?)" $rec
}
$summary=Invoke-MsiMember $db 'SummaryInformation' @(20) 'GetProperty'
$properties=@{1=1252;2='Installation Database';3='Sniply';4='Sniply';7='x64;1033';9=[guid]::NewGuid().ToString('B').ToUpperInvariant();14=500;15=10;18='Sniply';19=2}
foreach($entry in $properties.GetEnumerator()){
  Invoke-MsiMember $summary 'Property' @($entry.Key,$entry.Value) 'SetProperty'
}
Invoke-MsiMember $summary 'Persist'
New-MsiTable Property '[Property] CHAR(72) NOT NULL, [Value] CHAR(0) NOT NULL LOCALIZABLE PRIMARY KEY [Property]'
$product=(Get-Content 'setup/product.txt' -Raw).Trim()
$upgrade=(Get-Content 'setup/upgrade.txt' -Raw).Trim()
$props=@{ProductName='Sniply';ProductCode=$product;UpgradeCode=$upgrade;ProductVersion=$version;ProductLanguage='1033';Manufacturer='Sniply';INSTALLLEVEL='1';ARPNOMODIFY='1';ARPNOREPAIR='1';ARPPRODUCTICON='Sniply.ico';SecureCustomProperties='OLDVERSIONS;NEWERVERSIONS;INSTALLDIR;ARPINSTALLLOCATION';MSIRESTARTMANAGERCONTROL='Disable'}
foreach($entry in $props.GetEnumerator()){Add-MsiRow Property @{Property=$entry.Key;Value=$entry.Value}}
New-MsiTable Directory '[Directory] CHAR(72) NOT NULL, [Directory_Parent] CHAR(72), [DefaultDir] CHAR(255) NOT NULL LOCALIZABLE PRIMARY KEY [Directory]'
Add-MsiRow Directory @{Directory='TARGETDIR';DefaultDir='SourceDir'}
foreach($id in 'LocalAppDataFolder','ProgramMenuFolder','DesktopFolder'){Add-MsiRow Directory @{Directory=$id;Directory_Parent='TARGETDIR';DefaultDir='.'}}
Add-MsiRow Directory @{Directory='ProgramsDir';Directory_Parent='LocalAppDataFolder';DefaultDir='Programs'}
Add-MsiRow Directory @{Directory='INSTALLDIR';Directory_Parent='ProgramsDir';DefaultDir='Sniply'}
# During maintenance, restore the per-user location even when started from Windows Settings.
# AppSearch queries this table even for a directory lookup. Keep it empty:
# a SavedDir signature row would change the search to a file lookup.
New-MsiTable Signature '[Signature] CHAR(72) NOT NULL, [FileName] CHAR(255) NOT NULL, [MinVersion] CHAR(20), [MaxVersion] CHAR(20), [MinSize] LONG, [MaxSize] LONG, [MinDate] LONG, [MaxDate] LONG, [Languages] CHAR(255) PRIMARY KEY [Signature]'
New-MsiTable RegLocator '[Signature_] CHAR(72) NOT NULL, [Root] SHORT NOT NULL, [Key] CHAR(255) NOT NULL, [Name] CHAR(255), [Type] SHORT PRIMARY KEY [Signature_]'
Add-MsiRow RegLocator @{Signature_='SavedDir';Root=1;Key='Software\Sniply\Installer';Name='Main';Type=16}
New-MsiTable AppSearch '[Property] CHAR(72) NOT NULL, [Signature_] CHAR(72) NOT NULL PRIMARY KEY [Property], [Signature_]'
Add-MsiRow AppSearch @{Property='INSTALLDIR';Signature_='SavedDir'}
New-MsiTable Component '[Component] CHAR(72) NOT NULL, [ComponentId] CHAR(38), [Directory_] CHAR(72) NOT NULL, [Attributes] SHORT NOT NULL, [Condition] CHAR(255), [KeyPath] CHAR(72) PRIMARY KEY [Component]'
New-MsiTable Feature '[Feature] CHAR(38) NOT NULL, [Feature_Parent] CHAR(38), [Title] CHAR(64) LOCALIZABLE, [Description] CHAR(255) LOCALIZABLE, [Display] SHORT, [Level] SHORT NOT NULL, [Directory_] CHAR(72), [Attributes] SHORT NOT NULL PRIMARY KEY [Feature]'
New-MsiTable FeatureComponents '[Feature_] CHAR(38) NOT NULL, [Component_] CHAR(72) NOT NULL PRIMARY KEY [Feature_], [Component_]'
New-MsiTable Registry '[Registry] CHAR(72) NOT NULL, [Root] SHORT NOT NULL, [Key] CHAR(255) NOT NULL LOCALIZABLE, [Name] CHAR(255) LOCALIZABLE, [Value] CHAR(0) LOCALIZABLE, [Component_] CHAR(72) NOT NULL PRIMARY KEY [Registry]'
New-MsiTable Shortcut '[Shortcut] CHAR(72) NOT NULL, [Directory_] CHAR(72) NOT NULL, [Name] CHAR(128) NOT NULL LOCALIZABLE, [Component_] CHAR(72) NOT NULL, [Target] CHAR(72) NOT NULL, [Arguments] CHAR(255) LOCALIZABLE, [Description] CHAR(255) LOCALIZABLE, [Hotkey] SHORT, [Icon_] CHAR(72), [IconIndex] SHORT, [ShowCmd] SHORT, [WkDir] CHAR(72), [DisplayResourceDLL] CHAR(255), [DisplayResourceId] LONG, [DescriptionResourceDLL] CHAR(255), [DescriptionResourceId] LONG PRIMARY KEY [Shortcut]'
foreach($part in 'Main','Desktop','StartMenu'){
  $main=$part -eq 'Main'
  $id=if($main){'{61A15275-E7C0-4434-88E4-278B58D08131}'}elseif($part -eq 'StartMenu'){'{D626BBF9-C668-4C5F-8A94-9B9B11ED7F9B}'}else{'{1E336BB2-696B-49CC-BD70-4A92C9213E85}'}
  $where=if($part -eq 'StartMenu'){'ProgramMenuFolder'}else{'DesktopFolder'}
  $level=if($main){1}else{2}
  Add-MsiRow Component @{Component=$part;ComponentId=$id;Directory_='INSTALLDIR';Attributes=260;KeyPath=$part}
  Add-MsiRow Feature @{Feature=$part;Title=$part;Level=$level;Attributes=0}
  Add-MsiRow FeatureComponents @{Feature_=$part;Component_=$part}
  Add-MsiRow Registry @{Registry=$part;Root=1;Key='Software\Sniply\Installer';Name=$part;Value='[INSTALLDIR]';Component_=$part}
  if($main){continue}
  Add-MsiRow Shortcut @{Shortcut=$part;Directory_=$where;Name='Sniply';Component_=$part;Target='[#Sniply.exe]';WkDir='INSTALLDIR'}
}
New-MsiTable File '[File] CHAR(72) NOT NULL, [Component_] CHAR(72) NOT NULL, [FileName] CHAR(255) NOT NULL LOCALIZABLE, [FileSize] LONG NOT NULL, [Version] CHAR(72), [Language] CHAR(20), [Attributes] SHORT, [Sequence] SHORT NOT NULL PRIMARY KEY [File]'
# Advertise a per-user handler. Windows owns the user's choice. The Registry
# table ties these values to Main for rollback, upgrades and removal.
$caps='Software\Sniply\Capabilities'
$progid='Sniply.ScreenClip'
$class="Software\Classes\$progid"
$icon='"[#Sniply.exe]",0'
function Add-SniplyAssociation($id,$key,$name,$value) {
  $row=@{Registry="Capture.$id";Root=1;Key=$key;Value=$value;Component_='Main'}
  if($name){$row.Name=$name}
  Add-MsiRow Registry $row
}
Add-SniplyAssociation 'Name' $caps 'ApplicationName' 'Sniply'
Add-SniplyAssociation 'Description' $caps 'ApplicationDescription' 'Sniply screen capture and recording'
Add-SniplyAssociation 'Icon' $caps 'ApplicationIcon' $icon
Add-SniplyAssociation 'URL' "$caps\URLAssociations" 'ms-screenclip' $progid
Add-SniplyAssociation 'Class' $class $null 'URL:Sniply Screen Capture'
Add-SniplyAssociation 'Protocol' $class 'URL Protocol' '[SniplyEmptyString]'
Add-SniplyAssociation 'ClassIcon' "$class\DefaultIcon" $null $icon
Add-SniplyAssociation 'AppName' "$class\Application" 'ApplicationName' 'Sniply'
Add-SniplyAssociation 'AppIcon' "$class\Application" 'ApplicationIcon' $icon
Add-SniplyAssociation 'Command' "$class\shell\open\command" $null '"[#Sniply.exe]" --screenclip "%1"'
Add-SniplyAssociation 'Registration' 'Software\RegisteredApplications' 'Sniply' $caps
Add-MsiRow File @{File='Sniply.exe';Component_='Main';FileName='Sniply.exe';FileSize=$app.Length;Version="$version.0";Attributes=16384;Sequence=1}
New-MsiTable Media '[DiskId] SHORT NOT NULL, [LastSequence] SHORT NOT NULL, [DiskPrompt] CHAR(64) LOCALIZABLE, [Cabinet] CHAR(255), [VolumeLabel] CHAR(32), [Source] CHAR(72) PRIMARY KEY [DiskId]'
Add-MsiRow Media @{DiskId=1;LastSequence=1;Cabinet='#payload.cab'}
New-MsiTable Icon '[Name] CHAR(72) NOT NULL, [Data] OBJECT NOT NULL PRIMARY KEY [Name]'
Add-MsiStream 'Icon' 'Sniply.ico' (Resolve-Path 'icon.ico').Path
Add-MsiStream '_Streams' 'payload.cab' $cab
New-MsiTable Upgrade '[UpgradeCode] CHAR(38) NOT NULL, [VersionMin] CHAR(20), [VersionMax] CHAR(20), [Language] CHAR(255), [Attributes] LONG NOT NULL, [Remove] CHAR(255), [ActionProperty] CHAR(72) NOT NULL PRIMARY KEY [UpgradeCode], [VersionMin], [VersionMax], [Language], [Attributes]'
Add-MsiRow Upgrade @{UpgradeCode=$upgrade;VersionMin='0.0.0';VersionMax=$version;Attributes=256;ActionProperty='OLDVERSIONS'}
Add-MsiRow Upgrade @{UpgradeCode=$upgrade;VersionMin=$version;Attributes=2;ActionProperty='NEWERVERSIONS'}
New-MsiTable LaunchCondition '[Condition] CHAR(255) NOT NULL, [Description] CHAR(255) NOT NULL LOCALIZABLE PRIMARY KEY [Condition]'
Add-MsiRow LaunchCondition @{Condition='Installed OR NOT NEWERVERSIONS';Description='A newer version of Sniply is installed.'}
New-MsiTable InstallExecuteSequence '[Action] CHAR(72) NOT NULL, [Condition] CHAR(255), [Sequence] SHORT PRIMARY KEY [Action]'
Add-MsiRow InstallExecuteSequence @{Action='AppSearch';Condition='Installed AND NOT INSTALLDIR';Sequence=50}
$steps=[ordered]@{FindRelatedProducts=25;LaunchConditions=100;CostInitialize=800;FileCost=900;CostFinalize=1000;InstallValidate=1400;InstallInitialize=1500;RemoveExistingProducts=1501;ProcessComponents=1600;UnpublishFeatures=1800;RemoveRegistryValues=2600;RemoveShortcuts=3200;RemoveFiles=3500;RemoveFolders=3600;CreateFolders=3700;InstallFiles=4000;CreateShortcuts=4500;WriteRegistryValues=5000;RegisterUser=6000;RegisterProduct=6100;PublishFeatures=6300;PublishProduct=6400;InstallFinalize=6600}
foreach($entry in $steps.GetEnumerator()){Add-MsiRow InstallExecuteSequence @{Action=$entry.Key;Sequence=$entry.Value}}
Invoke-MsiMember $db 'Commit'
[void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($summary)
[void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($db)
$env:SNIPLY_MSI_PATH=$msi
Write-Host "MSI $msi"
if($Verify){
  # Verify the cabinet directory and the actual unpacked bytes before embedding it.
  $bytes=[IO.File]::ReadAllBytes($cab)
  $offset=[BitConverter]::ToUInt32($bytes,16)+16
  if([BitConverter]::ToUInt16($bytes,28) -ne 1 -or [Text.Encoding]::ASCII.GetString($bytes,$offset,11) -cne "Sniply.exe$([char]0)"){throw 'Unexpected cabinet file list'}
  $verifyDir=Join-Path $stage 'verify'
  [void][IO.Directory]::CreateDirectory($verifyDir)
  & expand.exe $cab '-F:*' $verifyDir | Out-Null
  if($LASTEXITCODE){throw 'Cabinet expansion failed'}
  $extracted=@(Get-ChildItem -LiteralPath $verifyDir -File)
  if($extracted.Count -ne 1 -or (Get-FileHash -LiteralPath $extracted[0].FullName).Hash -ne (Get-FileHash -LiteralPath $app.FullName).Hash){throw 'Portable binary mismatch'}
  cargo test @options --features setup --bin SniplySetup -- --test-threads=1
  if($LASTEXITCODE){throw 'Offline setup tests failed'}
}
if(!$PackageOnly){
  cargo build @options --features setup --bin SniplySetup
  if($LASTEXITCODE){throw 'Setup build failed'}
  Write-Host "Setup $target/release/SniplySetup.exe"
}
} finally {
  $env:SNIPLY_MSI_PATH=$previous
  Pop-Location
}
