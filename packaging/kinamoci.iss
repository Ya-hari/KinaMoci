; KinaMoci のインストールのウィザード(Inno Setup 6.7.4)。日本語と英語。
;
; このウィザードは殻。中身の確認・昇格・コピー・登録・巻き戻しは、scripts\windows\install.ps1 が行う。
; ここでは、zip と同じ中身を一時フォルダに展開して、install.ps1 を窓を出さずに動かし、
; 出力の「##STEP・##DATA・##LOG・##WARN・##ERROR」の行を画面の文にして、終了コードを画面に出すだけ。
;   0 = 登録して、サーバーも動いた / 1 = 失敗(元に戻した)/ 2 = 登録したが、サーバーは動いていない
;
; 昇格しない(PrivilegesRequired=lowest)。install.ps1 は、昇格する前の、使っている本人のプロセスで確認をして、
; 必要なところだけ昇格し直すため。ウィザード自身は、何も入れない(アンインストーラーも作らない)。
; 「アプリと機能」の項目とスタートメニューは、install.ps1 が作る。解除は、設定画面の解除のモード(--uninstall)が、インストール先の uninstall.ps1 を動かして行う。
;
; 使い方: ISCC /DAppVersion=0.1.0 /DPackageDir=<package.ps1 が作ったフォルダ> /O<出力先> packaging\kinamoci.iss
#ifndef AppVersion
  #error AppVersion を指定してください
#endif
#ifndef PackageDir
  #error PackageDir を指定してください
#endif

#define NumericVersion (Pos("-", AppVersion) > 0 ? Copy(AppVersion, 1, Pos("-", AppVersion) - 1) : AppVersion)

[Setup]
AppName=KinaMoci
AppVersion={#AppVersion}
AppPublisher=ya-hari
AppPublisherURL=https://github.com/Ya-hari/KinaMoci-ime
AppCopyright=Copyright (c) ya-hari
; setup.exe のプロパティの「詳細」。実行ファイル(build-support\version_info.rs)と同じ内容にする
VersionInfoProductName=KinaMoci
VersionInfoDescription=KinaMoci セットアップ
VersionInfoCopyright=Copyright (c) ya-hari
; 数字の欄には、先行版の「-alpha.1」などを入れられない。文字の欄(TextVersion)には、そのまま入れる
VersionInfoVersion={#NumericVersion}
VersionInfoTextVersion={#AppVersion}
VersionInfoProductVersion={#NumericVersion}
VersionInfoProductTextVersion={#AppVersion}
OutputBaseFilename=KinaMoci-{#AppVersion}-setup
PrivilegesRequired=lowest
CreateAppDir=no
Uninstallable=no
; 64 ビット版の PowerShell を使うために、64 ビットのモードで動かす。ARM64 の Windows は対象外
ArchitecturesAllowed=x64os
ArchitecturesInstallIn64BitMode=x64os
MinVersion=10.0
ShowLanguageDialog=yes
DisableWelcomePage=no
SetupIconFile=..\assets\brand\kinamoci.ico
WizardStyle=modern
; 絵は assets\brand から。左の大きい絵は make-wizard-images.ps1 で作る。画面の拡大率に合うものが選ばれる
WizardImageFile=images\wizard-large-202.png,images\wizard-large-252.png,images\wizard-large-303.png,images\wizard-large-404.png
WizardSmallImageFile=..\assets\brand\icons\kinamoci-64.png,..\assets\brand\icons\kinamoci-128.png,..\assets\brand\icons\kinamoci-256.png
Compression=lzma2
SolidCompression=yes

[Languages]
; 同意の画面は、本体(MIT OR Apache-2.0)の全文。LICENSE-MIT・LICENSE-APACHE とそろっていることは test-wizard.ps1 が確かめる
Name: "japanese"; MessagesFile: "compiler:Languages\Japanese.isl"; LicenseFile: "wizard-license.txt"; InfoBeforeFile: "wizard-info.txt"
Name: "english"; MessagesFile: "compiler:Default.isl"; LicenseFile: "wizard-license-en.txt"; InfoBeforeFile: "wizard-info-en.txt"

[CustomMessages]
japanese.TaskLogonStart=サインインしたときに、変換のサーバーを起動する(おすすめ。オフにすると、検索窓などで、はじめ変換できないことがあります)
english.TaskLogonStart=Start the conversion server when I sign in (recommended; if off, conversion may not work at first in places such as the search box)
japanese.TaskStartMenu=スタートメニューに「KinaMoci の設定」を入れる(「KinaMoci の復旧」は、いつも入ります)
english.TaskStartMenu=Add "KinaMoci Settings" to the Start menu (the recovery shortcut is always added)
japanese.TaskUpdateCheck=新しい版が出たら知らせる(GitHub のリリース一覧を読むだけで、打った内容は送りません)
english.TaskUpdateCheck=Tell me when a new version is out (only reads the release list on GitHub; nothing you type is sent)

japanese.AdminWarning=管理者として起動されています。ふつうは、ダブルクリックでそのまま起動してください(必要なときに、昇格を求めます)。%n%nこのまま続けますか?
english.AdminWarning=Setup was started as administrator. Normally, just double-click it; it asks for permission when needed.%n%nContinue anyway?

japanese.Seconds=秒
english.Seconds=s
japanese.ProgressTitle=インストールしています
english.ProgressTitle=Installing
japanese.ProgressSubtitle=途中で、管理者の確認が出ます。「はい」を選んでください。
english.ProgressSubtitle=Windows will ask for administrator permission. Choose Yes.
japanese.StepExtract=ファイルを展開しています…
english.StepExtract=Extracting files...
japanese.StepCheck=この PC の状態を確かめています…
english.StepCheck=Checking this PC...
japanese.StepStopServer=動いているサーバーを止めています…
english.StepStopServer=Stopping the running server...
japanese.StepAdmin=管理者の確認を待っています…
english.StepAdmin=Waiting for administrator permission...
japanese.StepCopy=プログラムをコピーしています…
english.StepCopy=Copying the program files...
japanese.StepData=辞書とモデルをコピーしています(%1)…
english.StepData=Copying the dictionaries and models (%1)...
japanese.StepRegister=IME を登録しています…
english.StepRegister=Registering the input method...
japanese.StepFinish=仕上げをしています…
english.StepFinish=Finishing up...
japanese.StepServer=サーバーを起動しています…
english.StepServer=Starting the server...

japanese.LogExtract=ファイルを展開しました
english.LogExtract=Extracted the files
japanese.LogCheckFiles=確認: 必要なファイルがそろっています
english.LogCheckFiles=Check: all files are present
japanese.LogCheckSpace=確認: 空き容量は足りています
english.LogCheckSpace=Check: enough free disk space
japanese.LogCheckIme=確認: Microsoft IME が日本語の言語リストにあります
english.LogCheckIme=Check: Microsoft IME is in the Japanese language list
japanese.LogServerStopped=動いていたサーバーを止めました
english.LogServerStopped=Stopped the running server
japanese.LogAdminOk=管理者の確認が許可されました
english.LogAdminOk=Administrator permission granted
japanese.LogCopied=コピー: %1
english.LogCopied=Copied: %1
japanese.LogSame=同じ内容なので、コピーしません: %1
english.LogSame=Unchanged, not copied: %1
japanese.LogOldRemoved=前の版のフォルダを消しました: %1 個
english.LogOldRemoved=Removed folders of older versions: %1
japanese.LogOldKept=使用中のため、残した前の版のフォルダ: %1 個
english.LogOldKept=Kept folders of older versions still in use: %1
japanese.LogOldSettings=残した前の版の設定画面を、新しくしました: %1 個
english.LogOldSettings=Updated the settings program in kept older versions: %1
japanese.LogOldSettingsFailed=新しくできなかった、前の版の設定画面: %1 個
english.LogOldSettingsFailed=Could not update the settings program in older versions: %1
japanese.LogRegCom=登録: COM のクラス
english.LogRegCom=Registered: COM class
japanese.LogRegTip=登録: 入力方式(TSF)
english.LogRegTip=Registered: text service (TSF)
japanese.LogRegProfile=登録: 日本語のプロファイル
english.LogRegProfile=Registered: Japanese language profile
japanese.LogRegCategory=登録: 入力方式の分類(カテゴリ)
english.LogRegCategory=Registered: text service categories
japanese.LogTaskOn=登録: ログオン時のサーバーの起動
english.LogTaskOn=Registered: start the server at sign-in
japanese.LogTaskOff=ログオン時の起動は、登録しません
english.LogTaskOff=Start at sign-in is not set up
japanese.LogEntry=登録: インストールされているアプリ
english.LogEntry=Registered: Installed apps
japanese.LogShortcutRecovery=登録: スタートメニューの「KinaMoci の復旧」
english.LogShortcutRecovery=Added to the Start menu: recovery
japanese.LogShortcutSettings=登録: スタートメニューの「KinaMoci の設定」
english.LogShortcutSettings=Added to the Start menu: settings
japanese.LogUpdateOn=設定: 更新を確かめる
english.LogUpdateOn=Set: check for updates
japanese.LogUpdateOff=設定: 更新は確かめない
english.LogUpdateOff=Set: do not check for updates
japanese.LogServerRunning=確認: サーバーが動いています
english.LogServerRunning=Check: the server is running
japanese.LogWarning=注意: %1
english.LogWarning=Warning: %1
japanese.LogError=エラー: %1
english.LogError=Error: %1

japanese.ErrorStart=PowerShell を起動できませんでした:
english.ErrorStart=Could not start PowerShell:
japanese.ErrorUnknown=インストールできませんでした。
english.ErrorUnknown=KinaMoci could not be installed.
japanese.ErrorFiles=インストールに必要なファイルがそろっていません。何も変更していません。もう一度ダウンロードしてください。
english.ErrorFiles=Some files needed for installation are missing. Nothing was changed. Please download the installer again.
japanese.ErrorSpace=空き容量が足りません(約 370 MB 要ります)。何も変更していません。
english.ErrorSpace=There is not enough free disk space (about 370 MB is needed). Nothing was changed.
japanese.ErrorNoIme=Microsoft IME が日本語の言語リストにないため、何も変更せずに止めました。%n%n「設定 > 時刻と言語 > 言語と地域 > 日本語 > 言語のオプション > キーボードの追加」で Microsoft IME を足してから、もう一度実行してください。
english.ErrorNoIme=Microsoft IME is not in the Japanese language list, so Setup stopped without changing anything.%n%nAdd it under Settings > Time & language > Language & region > Japanese > Language options > Add a keyboard, then run Setup again.
japanese.ErrorServerStop=動いている KinaMoci のサーバーを止められないため、何も変更せずに止めました。タスク マネージャーで kinamoci-server を終了してから、もう一度実行してください。
english.ErrorServerStop=The running KinaMoci server could not be stopped, so nothing was changed. End kinamoci-server in Task Manager, then run Setup again.
japanese.ErrorUac=管理者の確認が許可されなかったため、何も変更していません。
english.ErrorUac=Administrator permission was not granted. Nothing was changed.
japanese.ErrorCopy=ファイルをコピーできませんでした。登録は変更していません。
english.ErrorCopy=Files could not be copied. The registration was not changed.
japanese.ErrorRegister=入力方式の登録に失敗しました。元の状態に戻しています。
english.ErrorRegister=Registering the input method failed. The previous state was restored.
japanese.ErrorUnrecovered=入力方式の登録に失敗し、元の状態に戻せませんでした。%n%nWin+Space で Microsoft IME を選んでください。戻し方は、スタートメニューの「KinaMoci の復旧」か、GitHub の docs/guide/recovery.md にあります。
english.ErrorUnrecovered=Registering the input method failed, and the previous state could not be restored.%n%nPress Win+Space and choose Microsoft IME. To recover, use the KinaMoci recovery shortcut in the Start menu, or see docs/guide/recovery.md on GitHub.
japanese.ErrorLog=詳しい記録:
english.ErrorLog=Details (in Japanese):

japanese.WarnLogonRun=ログオン時の起動は、代わりの方法で登録しました(ログオンの数分後に起動することがあります)。
english.WarnLogonRun=Start at sign-in was set up another way; it may start a few minutes after you sign in.
japanese.WarnLogon=ログオン時の起動を登録できませんでした。
english.WarnLogon=Start at sign-in could not be set up.
japanese.WarnTaskDisabled=ログオン時の起動のタスクは、無効のままです。
english.WarnTaskDisabled=The sign-in task is still disabled, as you left it.
japanese.WarnEntry=「インストールされているアプリ」に登録できませんでした。
english.WarnEntry=KinaMoci could not be added to Installed apps.
japanese.WarnStartMenu=スタートメニューに登録できませんでした。
english.WarnStartMenu=The Start menu shortcuts could not be created.
japanese.WarnUpdate=更新の確かめを設定できませんでした。
english.WarnUpdate=Checking for updates could not be set up.

japanese.Finished=KinaMoci を登録しました。Win+Space で「日本語 - KinaMoci」を選んで使います。%n%n開いているアプリは、開き直すと新しい版になります。タスクバーや検索などは、次にサインインしたときに新しくなります。%n%n既定の入力方式は、変えていません。解除は「設定 > アプリ > インストールされているアプリ」からできます。
english.Finished=KinaMoci is registered. Press Win+Space and choose KinaMoci under Japanese.%n%nReopen an app to use this version in it. The taskbar and Search switch the next time you sign in.%n%nYour default input method was not changed. You can remove KinaMoci from Settings > Apps > Installed apps.
japanese.FinishedNoServer=KinaMoci を登録しましたが、サーバーが動いていません。ひらがなは打てますが、変換できません。%n%nサインインし直しても変換できないときは、次のログを見てください。%n%LOCALAPPDATA%\KinaMoci\log\server.log
english.FinishedNoServer=KinaMoci is registered, but its server is not running. You can type hiragana, but conversion does not work.%n%nIf conversion still does not work after you sign in again, check this log.%n%LOCALAPPDATA%\KinaMoci\log\server.log
japanese.OpenUsage=使い方を開く
english.OpenUsage=Open the usage guide (in Japanese)

[Tasks]
; IME の登録そのものは、選べない(このウィザードの目的なので)
Name: "logonstart"; Description: "{cm:TaskLogonStart}"
Name: "startmenu"; Description: "{cm:TaskStartMenu}"
Name: "updatecheck"; Description: "{cm:TaskUpdateCheck}"

[Files]
Source: "{#PackageDir}\*"; DestDir: "{tmp}\pkg"; Flags: dontcopy recursesubdirs

[Run]
; 完了画面の「使い方を開く」。入れた DLL と同じフォルダの設定画面を開く(静かなインストールでは、開かない)
Filename: "{code:SettingsExe}"; Parameters: "--page usage"; Description: "{cm:OpenUsage}"; Flags: postinstall nowait skipifsilent; Check: CanOpenUsage

[Code]
const
  UninstallKey = 'SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\KinaMoci';
  { 進み具合のバーの目盛り: 展開・確認・管理者の確認・プログラム・辞書とモデル 8 つ・登録・仕上げ・サーバー }
  StepCount = 16;

var
  InstallCode: Integer;
  ErrorText, Warnings: String;
  Progress: TOutputProgressWizardPage;
  LogBox: TNewMemo;
  TasksPreset: Boolean;
  StepBase: String;

{ 登録されている DLL と同じフォルダの、設定画面。分からなければ空。キーは scripts\windows\common.ps1 と同じ }
function SettingsExe(Param: String): String;
var
  Dll: String;
begin
  Result := '';
  if RegQueryStringValue(HKLM64, 'SOFTWARE\Classes\CLSID\{2CAD496E-FA02-4ADF-997C-75CF3CB88486}\InprocServer32', '', Dll) then
    Result := ExtractFilePath(Dll) + 'kinamoci-settings.exe';
end;

function CanOpenUsage(): Boolean;
begin
  Result := ((InstallCode = 0) or (InstallCode = 2)) and FileExists(SettingsExe(''));
end;

function InitializeSetup(): Boolean;
begin
  Result := True;
  { 管理者として起動すると、install.ps1 の事前の確認が、使っている本人ではなく管理者の設定を見ることがある }
  if IsAdmin() then
    Result := SuppressibleMsgBox(CustomMessage('AdminWarning'), mbConfirmation, MB_YESNO or MB_DEFBUTTON2, IDYES) = IDYES;
end;

function HasTasksParameter(): Boolean;
var
  I: Integer;
begin
  Result := False;
  for I := 1 to ParamCount do
    if Pos('/TASKS=', Uppercase(ParamStr(I))) = 1 then
      Result := True;
end;

{ 入れ直すときは、前の選択にしておく(install.ps1 が「アプリと機能」の項目に残す) }
procedure PresetTask(const RootKey: Integer; const Key, Value, Task: String);
var
  Stored: Cardinal;
begin
  if RegQueryDWordValue(RootKey, Key, Value, Stored) and (Stored = 0) then
    WizardSelectTasks('!' + Task);
end;

{ 記録の欄に 1 行足して、いちばん下を見せる }
procedure AddLog(const Line: String);
begin
  LogBox.Lines.Add(Line);
  SendMessage(LogBox.Handle, $0115 { WM_VSCROLL }, 7 { SB_BOTTOM }, 0);
end;

procedure Step(const Name: String; const Position: Integer);
begin
  StepBase := CustomMessage(Name);
  Progress.SetText(StepBase, '');
  Progress.SetProgress(Position, StepCount);
end;

{ 辞書は大きいので、何番目かを出す。値は「2/8」の形 }
procedure DataStep(const Value: String);
var
  Index: Integer;
begin
  Index := StrToIntDef(Copy(Value, 1, Pos('/', Value) - 1), 1);
  StepBase := FmtMessage(CustomMessage('StepData'), [Value]);
  Progress.SetText(StepBase, '');
  Progress.SetProgress(4 + Index, StepCount);
end;

procedure Warn(const Name: String);
begin
  Warnings := Warnings + #13#10#13#10 + CustomMessage(Name);
  AddLog(FmtMessage(CustomMessage('LogWarning'), [CustomMessage(Name)]));
end;

{ 「##LOG コード 名前」の「コード 名前」の部分を、記録の欄に出す。知らないコードは、何もしない }
procedure LogReport(const Value: String);
var
  Code, Arg, Name: String;
  Space: Integer;
begin
  Space := Pos(' ', Value);
  if Space = 0 then
  begin
    Code := Value;
    Arg := '';
  end
  else
  begin
    Code := Copy(Value, 1, Space - 1);
    Arg := Copy(Value, Space + 1, Length(Value));
  end;
  case Code of
    'check-files': Name := 'LogCheckFiles';
    'check-space': Name := 'LogCheckSpace';
    'check-ime': Name := 'LogCheckIme';
    'server-stopped': Name := 'LogServerStopped';
    'admin-ok': Name := 'LogAdminOk';
    'copied': Name := 'LogCopied';
    'same': Name := 'LogSame';
    'old-removed': Name := 'LogOldRemoved';
    'old-kept': Name := 'LogOldKept';
    'old-settings': Name := 'LogOldSettings';
    'old-settings-failed': Name := 'LogOldSettingsFailed';
    'reg-com': Name := 'LogRegCom';
    'reg-tip': Name := 'LogRegTip';
    'reg-profile': Name := 'LogRegProfile';
    'reg-category': Name := 'LogRegCategory';
    'task-on': Name := 'LogTaskOn';
    'task-off': Name := 'LogTaskOff';
    'entry': Name := 'LogEntry';
    'shortcut-recovery': Name := 'LogShortcutRecovery';
    'shortcut-settings': Name := 'LogShortcutSettings';
    'update-on': Name := 'LogUpdateOn';
    'update-off': Name := 'LogUpdateOff';
    'server-running': Name := 'LogServerRunning';
  else
    exit;
  end;
  AddLog(FmtMessage(CustomMessage(Name), [Arg]));
end;

{ install.ps1 の「##種類 値」の行を、画面の文にする。知らない値は、何もしない }
procedure OnOutput(const S: String; const Error, FirstLine: Boolean);
begin
  if Pos('##LOG ', S) = 1 then LogReport(Copy(S, 7, Length(S)))
  else if Pos('##DATA ', S) = 1 then DataStep(Copy(S, 8, Length(S)))
  else if Pos('##TICK ', S) = 1 then Progress.SetText(StepBase + ' (' + Copy(S, 8, Length(S)) + ' ' + CustomMessage('Seconds') + ')', '')
  else if S = '##STEP check' then Step('StepCheck', 2)
  else if S = '##STEP stopserver' then Step('StepStopServer', 2)
  else if S = '##STEP admin' then Step('StepAdmin', 3)
  else if S = '##STEP copy' then Step('StepCopy', 4)
  else if S = '##STEP register' then Step('StepRegister', 13)
  else if S = '##STEP finish' then Step('StepFinish', 14)
  else if S = '##STEP server' then Step('StepServer', 15)
  else if S = '##WARN logonrun' then Warn('WarnLogonRun')
  else if S = '##WARN logon' then Warn('WarnLogon')
  else if S = '##WARN taskdisabled' then Warn('WarnTaskDisabled')
  else if S = '##WARN entry' then Warn('WarnEntry')
  else if S = '##WARN startmenu' then Warn('WarnStartMenu')
  else if S = '##WARN update' then Warn('WarnUpdate')
  else if S = '##ERROR files' then ErrorText := CustomMessage('ErrorFiles')
  else if S = '##ERROR space' then ErrorText := CustomMessage('ErrorSpace')
  else if S = '##ERROR noime' then ErrorText := CustomMessage('ErrorNoIme')
  else if S = '##ERROR serverstop' then ErrorText := CustomMessage('ErrorServerStop')
  else if S = '##ERROR uac' then ErrorText := CustomMessage('ErrorUac')
  else if S = '##ERROR copy' then ErrorText := CustomMessage('ErrorCopy')
  else if S = '##ERROR register' then ErrorText := CustomMessage('ErrorRegister')
  else if S = '##ERROR unrecovered' then ErrorText := CustomMessage('ErrorUnrecovered');
end;

function OnOff(const Selected: Boolean): String;
begin
  if Selected then Result := 'on' else Result := 'off';
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Package, Params: String;
begin
  Result := '';
  ErrorText := '';
  Warnings := '';
  Progress := CreateOutputProgressPage(CustomMessage('ProgressTitle'), CustomMessage('ProgressSubtitle'));
  Progress.SetText(CustomMessage('StepExtract'), '');
  Progress.SetProgress(0, StepCount);
  LogBox := TNewMemo.Create(Progress);
  LogBox.Parent := Progress.Surface;
  LogBox.Top := Progress.ProgressBar.Top + Progress.ProgressBar.Height + ScaleY(12);
  LogBox.Width := Progress.SurfaceWidth;
  LogBox.Height := Progress.SurfaceHeight - LogBox.Top;
  LogBox.ReadOnly := True;
  LogBox.ScrollBars := ssVertical;
  Progress.Show;
  try
    ExtractTemporaryFiles('{tmp}\pkg\*');
    Progress.SetProgress(1, StepCount);
    AddLog(CustomMessage('LogExtract'));
    Package := ExpandConstant('{tmp}\pkg');
    Params := '-NoProfile -ExecutionPolicy Bypass -File ' + AddQuotes(Package + '\scripts\windows\install.ps1') +
      ' -Dll ' + AddQuotes(Package + '\bin\kinamoci_tsf.dll') +
      ' -Server ' + AddQuotes(Package + '\bin\kinamoci-server.exe') +
      ' -Ctl ' + AddQuotes(Package + '\bin\kinamoci-ctl.exe') +
      ' -DataDir ' + AddQuotes(Package + '\data') +
      ' -Report';
    if ActiveLanguage = 'english' then Params := Params + ' -Language en' else Params := Params + ' -Language ja';
    { 画面のないインストールで /TASKS の指定がなければ、渡さない(install.ps1 が、前の選択を引き継ぐ) }
    if (not WizardSilent) or HasTasksParameter() then
      Params := Params + ' -LogonStart ' + OnOff(WizardIsTaskSelected('logonstart')) +
        ' -StartMenu ' + OnOff(WizardIsTaskSelected('startmenu')) +
        ' -UpdateCheck ' + OnOff(WizardIsTaskSelected('updatecheck'));
    { 出力を読むので、PowerShell の窓は出ない。作業フォルダは system32 にする(起動したサーバーが、一時フォルダを開いたままにしないように) }
    if not ExecAndLogOutput(ExpandConstant('{sys}\WindowsPowerShell\v1.0\powershell.exe'), Params, ExpandConstant('{sys}'),
      SW_SHOWNORMAL, ewWaitUntilTerminated, InstallCode, @OnOutput) then
      Result := CustomMessage('ErrorStart') + ' ' + SysErrorMessage(InstallCode)
    else if (InstallCode <> 0) and (InstallCode <> 2) then
    begin
      if ErrorText = '' then ErrorText := CustomMessage('ErrorUnknown');
      Result := ErrorText + #13#10#13#10 + CustomMessage('ErrorLog') + ' ' + GetEnv('TEMP') + '\KinaMoci-setup.log';
    end;
    { 失敗したら、記録の欄に、エラーと記録の場所を足す。欄の中身は、次の画面に残す(CurPageChanged) }
    if Result <> '' then
    begin
      ErrorText := Result;
      AddLog(FmtMessage(CustomMessage('LogError'), [Result]));
    end;
  finally
    Progress.Hide;
  end;
end;

procedure CurPageChanged(CurPageID: Integer);
begin
  if (CurPageID = wpSelectTasks) and not TasksPreset and not HasTasksParameter() then
  begin
    TasksPreset := True;
    PresetTask(HKLM64, UninstallKey, 'KinaMociLogonStart', 'logonstart');
    PresetTask(HKLM64, UninstallKey, 'KinaMociStartMenu', 'startmenu');
    { 「更新を確かめる」は本人の設定(設定画面と同じ値) }
    PresetTask(HKCU, 'Software\KinaMoci', 'UpdateCheck', 'updatecheck');
  end;
  { 失敗の画面。上に理由、下に、それまでの記録 }
  if (CurPageID = wpPreparing) and (ErrorText <> '') then
  begin
    WizardForm.PreparingLabel.AdjustHeight;
    WizardForm.PreparingMemo.Top := WizardForm.PreparingLabel.Top + WizardForm.PreparingLabel.Height + ScaleY(12);
    WizardForm.PreparingMemo.Left := WizardForm.PreparingLabel.Left;
    WizardForm.PreparingMemo.Width := WizardForm.PreparingLabel.Width;
    WizardForm.PreparingMemo.Height := WizardForm.PreparingPage.ClientHeight - WizardForm.PreparingMemo.Top;
    WizardForm.PreparingMemo.ScrollBars := ssVertical;
    WizardForm.PreparingMemo.WordWrap := True;
    WizardForm.PreparingMemo.Lines.Text := LogBox.Lines.Text;
    WizardForm.PreparingMemo.Visible := True;
    SendMessage(WizardForm.PreparingMemo.Handle, $0115, 7, 0);
  end;
  if CurPageID <> wpFinished then
    exit;
  if InstallCode = 2 then
    WizardForm.FinishedLabel.Caption := CustomMessage('FinishedNoServer') + Warnings
  else
    WizardForm.FinishedLabel.Caption := CustomMessage('Finished') + Warnings;
  { ラベルの高さは、元の文に合わせてある。直さないと、長い文は下が切れる }
  WizardForm.FinishedLabel.AdjustHeight;
  { 文が伸びた分、「使い方を開く」のチェックを下げる(重ならないように) }
  WizardForm.RunList.Top := WizardForm.FinishedLabel.Top + WizardForm.FinishedLabel.Height + ScaleY(12);
end;
