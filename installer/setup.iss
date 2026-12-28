; Biên dịch: ISCC installer\setup.iss  (sau khi chạy cargo build --release)
#ifndef Version
  #define Version "1.2.0"
#endif

[Setup]
AppId={{7C0B7C1E-52A4-4B0B-9E0D-6B1F0C2D9A31}
AppName=Chụp Nhanh
AppVersion={#Version}
AppVerName=Chụp Nhanh {#Version}
VersionInfoVersion={#Version}
DefaultDirName={localappdata}\Programs\ChupNhanh
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableReadyPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
MinVersion=10.0
OutputDir=..\dist
OutputBaseFilename=ChupNhanh-Setup-{#Version}
SetupIconFile=..\assets\icon.ico
UninstallDisplayIcon={app}\ChupNhanh.exe
Compression=lzma2/max
SolidCompression=yes
CloseApplications=yes
RestartApplications=no

[Messages]
SetupAppTitle=Cài đặt
SetupWindowTitle=Cài đặt %1
WelcomeLabel1=Cài đặt [name]
WelcomeLabel2=Chương trình sẽ cài [name/ver] vào máy tính của bạn.
WizardSelectTasks=Tùy chọn
SelectTasksDesc=Bạn muốn thiết lập thêm gì?
SelectTasksLabel2=Chọn các mục bên dưới rồi bấm Cài đặt.
WizardInstalling=Đang cài đặt
InstallingLabel=Vui lòng chờ trong giây lát.
FinishedHeadingLabel=Đã cài xong [name]
FinishedLabel=Bấm Ctrl+Alt+X để chụp màn hình bất cứ lúc nào. Muốn đổi phím, nhấp phải vào biểu tượng ở khay hệ thống.
FinishedLabelNoIcons=Bấm Ctrl+Alt+X để chụp màn hình bất cứ lúc nào. Muốn đổi phím, nhấp phải vào biểu tượng ở khay hệ thống.
ClickFinish=Bấm Hoàn tất để đóng cửa sổ này.
ButtonNext=&Tiếp >
ButtonBack=< &Quay lại
ButtonInstall=&Cài đặt
ButtonCancel=Hủy
ButtonFinish=&Hoàn tất
ExitSetupTitle=Thoát cài đặt
ExitSetupMessage=Chưa cài xong. Bạn có muốn thoát không?

[Tasks]
Name: autostart; Description: "Khởi động cùng Windows"
Name: desktopicon; Description: "Tạo biểu tượng ngoài màn hình"; Flags: unchecked

[Files]
Source: "..\target\release\ChupNhanh.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\Chụp Nhanh"; Filename: "{app}\ChupNhanh.exe"
Name: "{userdesktop}\Chụp Nhanh"; Filename: "{app}\ChupNhanh.exe"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "ChupNhanh"; ValueData: """{app}\ChupNhanh.exe"" --tray"; Tasks: autostart; Check: not IsUpdate
; Gỡ cài đặt thì luôn xóa mục khởi động, kể cả khi được bật từ menu của ứng dụng.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "ChupNhanh"; Flags: uninsdeletevalue

Root: HKCU; Subkey: "Software\ChupNhanh"; Flags: dontcreatekey uninsdeletekey

[Run]
Filename: "{app}\ChupNhanh.exe"; Description: "Chạy Chụp Nhanh ngay"; Flags: nowait postinstall skipifsilent
; Ứng dụng tự cập nhật: cài im lặng xong thì mở lại.
Filename: "{app}\ChupNhanh.exe"; Parameters: "--tray --updated"; Flags: nowait; Check: IsUpdate

[Code]
// Khi tự cập nhật thì giữ nguyên lựa chọn khởi động cùng Windows hiện có.
function IsUpdate: Boolean;
begin
  Result := ExpandConstant('{param:update|0}') = '1';
end;

[UninstallRun]
Filename: "{sys}\taskkill.exe"; Parameters: "/f /im ChupNhanh.exe"; Flags: runhidden; RunOnceId: "KillApp"
