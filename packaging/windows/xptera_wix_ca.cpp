// Native Win32 MSI Custom Action for modern Windows File Explorer folder picker
// (IFileOpenDialog + FOS_PICKFOLDERS), replacing legacy MSI BrowseDlg.
#ifndef UNICODE
#define UNICODE
#endif
#ifndef _UNICODE
#define _UNICODE
#endif
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#ifndef NOMINMAX
#define NOMINMAX
#endif

#include <windows.h>
#include <msi.h>
#include <msiquery.h>
#include <shlobj.h>
#include <shobjidl.h>
#include <shlwapi.h>
#include <tlhelp32.h>

#include <algorithm>
#include <cwctype>
#include <string>
#include <thread>
#include <vector>

namespace {

constexpr wchar_t kDefaultSubdir[] = L"X-Ptera";
constexpr wchar_t kInstallRootProp[] = L"INSTALL_ROOT";
constexpr wchar_t kPickedDirProp[] = L"XPTERA_PICKED_DIR";

std::wstring getMsiProperty(MSIHANDLE hInstall, const wchar_t *name)
{
    DWORD len = 0;
    UINT rc = MsiGetPropertyW(hInstall, name, const_cast<LPWSTR>(L""), &len);
    if (rc != ERROR_MORE_DATA || len == 0) {
        return {};
    }
    std::wstring buf(len + 1, L'\0');
    DWORD cap = len + 1;
    if (MsiGetPropertyW(hInstall, name, buf.data(), &cap) != ERROR_SUCCESS) {
        return {};
    }
    buf.resize(cap);
    return buf;
}

bool dirExists(const std::wstring &path)
{
    if (path.empty()) return false;
    DWORD attr = GetFileAttributesW(path.c_str());
    return attr != INVALID_FILE_ATTRIBUTES && (attr & FILE_ATTRIBUTE_DIRECTORY) != 0;
}

std::wstring findNearestExistingDir(std::wstring path)
{
    while (path.size() > 3 && (path.back() == L'\\' || path.back() == L'/')) {
        path.pop_back();
    }
    while (!path.empty()) {
        if (dirExists(path)) {
            return path;
        }
        size_t pos = path.find_last_of(L"\\/");
        if (pos == std::wstring::npos) {
            break;
        }
        if (pos <= 2 && path.size() >= 2 && path[1] == L':') {
            std::wstring root = path.substr(0, 3);
            return dirExists(root) ? root : std::wstring();
        }
        path.resize(pos);
    }
    return {};
}

bool isDirNonEmpty(const std::wstring &dir)
{
    std::wstring pattern = dir;
    if (!pattern.empty() && pattern.back() != L'\\') {
        pattern.push_back(L'\\');
    }
    pattern.push_back(L'*');

    WIN32_FIND_DATAW fd{};
    HANDLE hFind = FindFirstFileW(pattern.c_str(), &fd);
    if (hFind == INVALID_HANDLE_VALUE) {
        return false;
    }
    bool hasEntries = false;
    do {
        if (wcscmp(fd.cFileName, L".") != 0 && wcscmp(fd.cFileName, L"..") != 0) {
            hasEntries = true;
            break;
        }
    } while (FindNextFileW(hFind, &fd));
    FindClose(hFind);
    return hasEntries;
}

bool containsCaseInsensitive(const std::wstring &haystack, const wchar_t *needle)
{
    std::wstring lowerH = haystack;
    std::wstring lowerN = needle;
    std::transform(lowerH.begin(), lowerH.end(), lowerH.begin(), [](wchar_t c) { return static_cast<wchar_t>(towlower(c)); });
    std::transform(lowerN.begin(), lowerN.end(), lowerN.begin(), [](wchar_t c) { return static_cast<wchar_t>(towlower(c)); });
    return lowerH.find(lowerN) != std::wstring::npos;
}

bool isDriveRoot(const std::wstring &path)
{
    return (path.size() == 2 && path[1] == L':') ||
           (path.size() == 3 && path[1] == L':' && (path[2] == L'\\' || path[2] == L'/'));
}

HWND findInstallerWindow()
{
    HWND active = GetActiveWindow();
    if (active && IsWindowVisible(active)) {
        return active;
    }
    HWND fg = GetForegroundWindow();
    if (fg && IsWindowVisible(fg)) {
        DWORD fgPid = 0;
        GetWindowThreadProcessId(fg, &fgPid);
        if (fgPid == GetCurrentProcessId()) {
            return fg;
        }
    }

    struct SearchCtx {
        DWORD pid;
        HWND found;
    } ctx{GetCurrentProcessId(), nullptr};

    EnumWindows(
        [](HWND hwnd, LPARAM lParam) -> BOOL {
            auto *c = reinterpret_cast<SearchCtx *>(lParam);
            if (!IsWindowVisible(hwnd)) {
                return TRUE;
            }
            DWORD pid = 0;
            GetWindowThreadProcessId(hwnd, &pid);
            if (pid != c->pid) {
                return TRUE;
            }
            wchar_t cls[64]{};
            GetClassNameW(hwnd, cls, 64);
            if (wcscmp(cls, L"MsiDialogCloseClass") == 0 || wcscmp(cls, L"MsiDialogNoCloseClass") == 0) {
                c->found = hwnd;
                return FALSE;
            }
            return TRUE;
        },
        reinterpret_cast<LPARAM>(&ctx));

    return ctx.found;
}

std::wstring runModernFolderPickerSta(HWND owner, const std::wstring &initialDir)
{
    std::wstring selected;
    IFileOpenDialog *pDialog = nullptr;
    HRESULT hr = CoCreateInstance(CLSID_FileOpenDialog, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&pDialog));
    if (FAILED(hr) || !pDialog) {
        return selected;
    }

    DWORD opts = 0;
    if (SUCCEEDED(pDialog->GetOptions(&opts))) {
        pDialog->SetOptions(opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST | FOS_DONTADDTORECENT);
    }

    // Explicit UTF-16 codepoints: "选择安装目录" / "选择此文件夹" (immune to MSVC local codepage)
    pDialog->SetTitle(L"\u9009\u62E9\u5B89\u88C5\u76EE\u5F55");
    pDialog->SetOkButtonLabel(L"\u9009\u62E9\u6B64\u6587\u4EF6\u5939");

    std::wstring startDir = findNearestExistingDir(initialDir);
    if (!startDir.empty()) {
        IShellItem *pFolder = nullptr;
        if (SUCCEEDED(SHCreateItemFromParsingName(startDir.c_str(), nullptr, IID_PPV_ARGS(&pFolder))) && pFolder) {
            pDialog->SetFolder(pFolder);
            pFolder->Release();
        }
    }

    if (SUCCEEDED(pDialog->Show(owner))) {
        IShellItem *pResult = nullptr;
        if (SUCCEEDED(pDialog->GetResult(&pResult)) && pResult) {
            PWSTR pszPath = nullptr;
            if (SUCCEEDED(pResult->GetDisplayName(SIGDN_FILESYSPATH, &pszPath)) && pszPath) {
                selected = pszPath;
                CoTaskMemFree(pszPath);
            }
            pResult->Release();
        }
    }

    pDialog->Release();
    return selected;
}

std::wstring pickFolderModern(HWND owner, const std::wstring &initialDir)
{
    HRESULT hr = CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
    if (SUCCEEDED(hr)) {
        std::wstring result = runModernFolderPickerSta(owner, initialDir);
        CoUninitialize();
        return result;
    }
    if (hr == RPC_E_CHANGED_MODE) {
        // MSI UI thread is MTA; run IFileOpenDialog on a dedicated STA thread so COM never fails.
        std::wstring result;
        std::thread staThread([&]() {
            HRESULT thrHr = CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
            if (SUCCEEDED(thrHr)) {
                result = runModernFolderPickerSta(owner, initialDir);
                CoUninitialize();
            }
        });
        staThread.join();
        return result;
    }
    return {};
}

} // namespace

extern "C" __declspec(dllexport) UINT __stdcall BrowseInstallDir(MSIHANDLE hInstall)
{
    MsiSetPropertyW(hInstall, kPickedDirProp, L"");

    std::wstring currentDir = getMsiProperty(hInstall, kInstallRootProp);
    HWND owner = findInstallerWindow();
    std::wstring picked = pickFolderModern(owner, currentDir);
    if (picked.empty()) {
        return ERROR_SUCCESS;
    }

    // Prevent accidentally scattering app files into drive roots or existing unrelated folders
    // (e.g. D:\ or D:\Programs) while still respecting empty custom folders created by the user.
    std::wstring trimmed = picked;
    while (trimmed.size() > 3 && (trimmed.back() == L'\\' || trimmed.back() == L'/')) {
        trimmed.pop_back();
    }
    std::wstring leaf = trimmed;
    size_t slash = trimmed.find_last_of(L"\\/");
    if (slash != std::wstring::npos && slash + 1 < trimmed.size()) {
        leaf = trimmed.substr(slash + 1);
    }

    if (isDriveRoot(trimmed) || (!containsCaseInsensitive(leaf, L"ptera") && isDirNonEmpty(trimmed))) {
        if (!trimmed.empty() && trimmed.back() != L'\\') {
            trimmed.push_back(L'\\');
        }
        trimmed += kDefaultSubdir;
    }

    if (!trimmed.empty() && trimmed.back() != L'\\') {
        trimmed.push_back(L'\\');
    }

    MsiSetPropertyW(hInstall, kPickedDirProp, trimmed.c_str());
    return ERROR_SUCCESS;
}

// Gracefully close any running XPtera.exe (or legacy YiLong16XGui.exe) before MSI InstallValidate/upgrade/uninstall
// so tray-resident or older instances never stall Windows Installer Restart Manager.
extern "C" __declspec(dllexport) UINT __stdcall CloseRunningApp(MSIHANDLE /*hInstall*/)
{
    HANDLE snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    if (snap == INVALID_HANDLE_VALUE) {
        return ERROR_SUCCESS;
    }

    std::vector<DWORD> pids;
    PROCESSENTRY32W entry{};
    entry.dwSize = sizeof(entry);
    if (Process32FirstW(snap, &entry)) {
        do {
            if (_wcsicmp(entry.szExeFile, L"XPtera.exe") == 0 ||
                _wcsicmp(entry.szExeFile, L"YiLong16XGui.exe") == 0) {
                pids.push_back(entry.th32ProcessID);
            }
        } while (Process32NextW(snap, &entry));
    }
    CloseHandle(snap);

    if (pids.empty()) {
        return ERROR_SUCCESS;
    }

    // Step 1: Send graceful shutdown messages to all top-level windows of target PIDs
    struct CloseCtx {
        const std::vector<DWORD> *pids;
    } ctx{&pids};
    EnumWindows(
        [](HWND hwnd, LPARAM lParam) -> BOOL {
            auto *c = reinterpret_cast<CloseCtx *>(lParam);
            DWORD pid = 0;
            GetWindowThreadProcessId(hwnd, &pid);
            if (std::find(c->pids->begin(), c->pids->end(), pid) != c->pids->end()) {
                PostMessageW(hwnd, WM_ENDSESSION, TRUE, 0x00000001 /*ENDSESSION_CLOSEAPP*/);
                PostMessageW(hwnd, WM_CLOSE, 0, 0);
            }
            return TRUE;
        },
        reinterpret_cast<LPARAM>(&ctx));

    // Step 2: Wait up to 2.5s for clean exit; terminate only if a stale/older instance refuses to close
    std::vector<HANDLE> handles;
    for (DWORD pid : pids) {
        HANDLE hProc = OpenProcess(SYNCHRONIZE | PROCESS_TERMINATE, FALSE, pid);
        if (hProc) {
            handles.push_back(hProc);
        }
    }
    if (!handles.empty()) {
        DWORD count = static_cast<DWORD>(std::min<size_t>(handles.size(), MAXIMUM_WAIT_OBJECTS));
        DWORD waitRes = WaitForMultipleObjects(count, handles.data(), TRUE, 2500);
        if (waitRes == WAIT_TIMEOUT) {
            for (HANDLE hProc : handles) {
                if (WaitForSingleObject(hProc, 0) == WAIT_TIMEOUT) {
                    TerminateProcess(hProc, 0);
                    WaitForSingleObject(hProc, 1000);
                }
            }
        }
        for (HANDLE hProc : handles) {
            CloseHandle(hProc);
        }
    }
    return ERROR_SUCCESS;
}
