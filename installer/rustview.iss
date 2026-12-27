; rustview setup: a per-user install, no admin prompt. Built by yayinla.ps1:
;   ISCC.exe /DAppVersion=0.1.0 installer\rustview.iss   ->  dist\rustview-setup-0.1.0.exe
; The app does the rest on its own first start (no settings file yet): registers the file types, runs in the
; background, starts with Windows and opens Windows' Default apps page. None of that is repeated here, and no
; UserChoice or policy is ever written. Saved as UTF-8 with BOM, so Inno reads the Turkish text right.
; The French messages follow Inno's own French.isl: plain spaces before ? and straight apostrophes.

#ifndef AppVersion
  #error Pass the version: ISCC /DAppVersion=1.2.3 rustview.iss
#endif

[Setup]
; Fixed forever: Windows knows the installed app (and upgrades find it) by this id.
AppId={{A0A9E003-3FBA-42A6-B7F1-6655B3CB7F2E}
AppName=rustview
AppVersion={#AppVersion}
AppVerName=rustview {#AppVersion}
AppPublisher=VolaMito
AppPublisherURL=https://github.com/VolaMito/rustview
AppSupportURL=https://github.com/VolaMito/rustview/issues
AppUpdatesURL=https://github.com/VolaMito/rustview/releases
VersionInfoVersion={#AppVersion}
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\rustview
DisableProgramGroupPage=yes
OutputDir=..\dist
OutputBaseFilename=rustview-setup-{#AppVersion}
SetupIconFile=..\assets\rustview.ico
UninstallDisplayIcon={app}\rustview.exe
UninstallDisplayName=rustview
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
; PrepareToInstall closes rustview first; this catches any other window left (e.g. with "Tek pencere" off).
CloseApplications=yes
; rustview is started by [Run] below, not restarted by the Restart Manager.
RestartApplications=no

[Languages]
Name: "tr"; MessagesFile: "compiler:Languages\Turkish.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "de"; MessagesFile: "compiler:Languages\German.isl"
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "fr"; MessagesFile: "compiler:Languages\French.isl"
Name: "pt"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"
Name: "ru"; MessagesFile: "compiler:Languages\Russian.isl"
Name: "ja"; MessagesFile: "compiler:Languages\Japanese.isl"
Name: "ko"; MessagesFile: "compiler:Languages\Korean.isl"
; No Chinese: Inno Setup does not ship it, so the setup is in English there. The app itself is not.

[CustomMessages]
tr.LaunchApp=rustview'ı başlat
en.LaunchApp=Start rustview
de.LaunchApp=rustview starten
es.LaunchApp=Iniciar rustview
fr.LaunchApp=Démarrer rustview
pt.LaunchApp=Iniciar o rustview
ru.LaunchApp=Запустить rustview
ja.LaunchApp=rustview を起動
ko.LaunchApp=rustview 시작
tr.StillOpen=rustview hâlâ açık, kaydedilmemiş bir düzenleme olabilir. rustview'ı kapatıp kurulumu yeniden başlat.
en.StillOpen=rustview is still open, maybe with unsaved edits. Close rustview and run setup again.
de.StillOpen=rustview ist noch geöffnet, eventuell mit nicht gespeicherten Änderungen. rustview schließen und Setup erneut ausführen.
es.StillOpen=rustview sigue abierto, quizá con cambios sin guardar. Cierra rustview y vuelve a ejecutar el instalador.
fr.StillOpen=rustview est toujours ouvert, peut-être avec des modifications non enregistrées. Fermez rustview et relancez l'installation.
pt.StillOpen=O rustview ainda está aberto, talvez com edições não salvas. Feche o rustview e execute a instalação de novo.
ru.StillOpen=rustview всё ещё открыт, возможно, есть несохранённые изменения. Закройте rustview и запустите установку снова.
ja.StillOpen=rustview がまだ開いています。未保存の編集があるかもしれません。rustview を閉じてから、もう一度セットアップを実行してください。
ko.StillOpen=rustview가 아직 열려 있으며 저장되지 않은 편집 내용이 있을 수 있습니다. rustview를 닫고 설치를 다시 실행하세요.
tr.DeleteSettings=rustview'ın ayarları ve son açılan dosyalar listesi de silinsin mi?
en.DeleteSettings=Also delete rustview's settings and its list of recent files?
de.DeleteSettings=Auch die Einstellungen von rustview und die Liste der zuletzt geöffneten Dateien löschen?
es.DeleteSettings=¿Eliminar también la configuración de rustview y su lista de archivos recientes?
fr.DeleteSettings=Supprimer aussi les paramètres de rustview et sa liste de fichiers récents ?
pt.DeleteSettings=Excluir também as configurações do rustview e a lista de arquivos recentes?
ru.DeleteSettings=Удалить также параметры rustview и список недавних файлов?
ja.DeleteSettings=rustview の設定と最近使用したファイルの一覧も削除しますか？
ko.DeleteSettings=rustview 설정과 최근 파일 목록도 삭제할까요?

[InstallDelete]
; Left by the in-app updater.
Type: files; Name: "{app}\rustview.old"
Type: files; Name: "{app}\rustview.new"
Type: files; Name: "{app}\rustview.part"

[Files]
Source: "..\target\release\rustview.exe"; DestDir: "{app}"; Flags: ignoreversion
; shortcut: mpv is updated only by a new setup (the in-app updater replaces rustview.exe alone).
Source: "..\target\release\libmpv-2.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\rustview"; Filename: "{app}\rustview.exe"

[Run]
; An upgrade (the user has settings): the background copy that --quit closed comes back; it exits at once if
; running in the background is turned off.
Filename: "{app}\rustview.exe"; Parameters: "--background"; Flags: nowait; Check: HasSettings
; A first install: this start is the app's first run (see the top of this file).
Filename: "{app}\rustview.exe"; Description: "{cm:LaunchApp}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
; Closes rustview (asking about unsaved edits), then removes the ProgIDs, Capabilities, RegisteredApplications
; and the Run value. Before the files go, so the exe is still there.
Filename: "{app}\rustview.exe"; Parameters: "--quit"; Flags: runhidden waituntilterminated; RunOnceId: "Quit"
Filename: "{app}\rustview.exe"; Parameters: "--unregister"; Flags: runhidden waituntilterminated; RunOnceId: "Unregister"

[UninstallDelete]
Type: files; Name: "{app}\rustview.old"
Type: files; Name: "{app}\rustview.new"
Type: files; Name: "{app}\rustview.part"

[Code]
function HasSettings: Boolean;
begin
  Result := FileExists(ExpandConstant('{userappdata}\RustView\ayarlar.ini'));
end;

// The new exe asks the running rustview (installed or portable: its pipe is per session) to exit, as the tray's
// "Çıkış" would; it waits up to a minute for the unsaved-edits question.
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Code: Integer;
begin
  Result := '';
  ExtractTemporaryFile('rustview.exe');
  if Exec(ExpandConstant('{tmp}\rustview.exe'), '--quit', '', SW_HIDE, ewWaitUntilTerminated, Code) and (Code <> 0) then
    Result := CustomMessage('StillOpen');
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if (CurUninstallStep = usPostUninstall) and
     (SuppressibleMsgBox(CustomMessage('DeleteSettings'), mbConfirmation, MB_YESNO or MB_DEFBUTTON2, IDNO) = IDYES) then
  begin
    DelTree(ExpandConstant('{userappdata}\RustView'), True, True, True);
    DelTree(ExpandConstant('{localappdata}\RustView'), True, True, True);
  end;
end;
