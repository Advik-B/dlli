/* The Windows types every declaration in dlli can use without declaring
   them. Pointer-sized types follow the module being called (x86 or x64). */

#define TRUE 1
#define FALSE 0
#define NULL 0
#define MAX_PATH 260
#define INFINITE 0xFFFFFFFF
#define S_OK 0
#define S_FALSE 1

typedef unsigned char BYTE, UCHAR, UINT8, BOOLEAN, *PBYTE, *LPBYTE, *PUCHAR, *PBOOLEAN;
typedef signed char INT8;
typedef char CHAR, CCHAR, *PCHAR, *LPCH;
typedef wchar_t WCHAR, OLECHAR, *PWCHAR, *LPWCH;
typedef short SHORT, INT16, *PSHORT;
typedef unsigned short USHORT, WORD, UINT16, ATOM, LANGID, *PUSHORT, *PWORD, *LPWORD;
typedef int INT, BOOL, INT32, *PINT, *LPINT, *PBOOL, *LPBOOL;
typedef unsigned int UINT, UINT32, *PUINT;
typedef long LONG, HRESULT, NTSTATUS, *PLONG, *LPLONG;
typedef unsigned long ULONG, DWORD, DWORD32, COLORREF, LCID, ACCESS_MASK, REGSAM,
    *PULONG, *PDWORD, *LPDWORD, *LPCOLORREF;
typedef __int64 LONGLONG, INT64, LONG64, *PLONGLONG, *PINT64;
typedef unsigned __int64 ULONGLONG, UINT64, ULONG64, DWORD64, QWORD, *PULONGLONG, *PDWORD64;
typedef float FLOAT, *PFLOAT;
typedef double DOUBLE, DATE;
typedef short VARIANT_BOOL;

typedef signed char int8_t;
typedef short int16_t;
typedef int int32_t;
typedef __int64 int64_t;
typedef unsigned char uint8_t;
typedef unsigned short uint16_t;
typedef unsigned int uint32_t;
typedef unsigned __int64 uint64_t;
typedef uintptr_t size_t;
typedef intptr_t ptrdiff_t, ssize_t;

typedef intptr_t INT_PTR, LONG_PTR, SSIZE_T, *PINT_PTR, *PLONG_PTR;
typedef uintptr_t UINT_PTR, ULONG_PTR, SIZE_T, DWORD_PTR, *PUINT_PTR, *PULONG_PTR, *PSIZE_T,
    *PDWORD_PTR;
typedef UINT_PTR WPARAM;
typedef LONG_PTR LPARAM, LRESULT;

typedef void VOID, *PVOID, *LPVOID;
typedef const void *LPCVOID, *PCVOID;
typedef CHAR *LPSTR, *PSTR, *PSZ;
typedef const CHAR *LPCSTR, *PCSTR, *PCSZ;
typedef WCHAR *LPWSTR, *PWSTR, *BSTR, *LPOLESTR;
typedef const WCHAR *LPCWSTR, *PCWSTR, *LPCOLESTR;

typedef void *HANDLE, **PHANDLE, **LPHANDLE;
typedef HANDLE HWND, HINSTANCE, HMODULE, HKEY, HDC, HGDIOBJ, HBRUSH, HPEN, HFONT, HBITMAP,
    HICON, HCURSOR, HMENU, HRGN, HPALETTE, HMONITOR, HGLOBAL, HLOCAL, HRSRC, HACCEL, HHOOK,
    HDESK, HWINSTA, HKL, HGLRC, HDWP, HDROP, HTHEME, HIMAGELIST, HTREEITEM, SC_HANDLE,
    SERVICE_STATUS_HANDLE, HCRYPTPROV, HDEVINFO, HINTERNET, HSZ, HCONV, HMETAFILE,
    HENHMETAFILE, HCOLORSPACE, HPOWERNOTIFY, HRAWINPUT, HTOUCHINPUT, HGESTUREINFO;
typedef HKEY *PHKEY;
typedef HMODULE *PHMODULE;
typedef HWND *PHWND, *LPHWND;
typedef void *FARPROC, *PROC;

typedef struct _GUID {
    unsigned long Data1;
    unsigned short Data2;
    unsigned short Data3;
    unsigned char Data4[8];
} GUID, IID, CLSID, FMTID, *LPGUID, *PGUID, *LPIID, *LPCLSID;
typedef const GUID *REFGUID, *REFIID, *REFCLSID, *LPCGUID;

typedef struct tagRECT { LONG left; LONG top; LONG right; LONG bottom; }
    RECT, *PRECT, *LPRECT, RECTL, *PRECTL, *LPRECTL;
typedef const RECT *LPCRECT;
typedef struct tagPOINT { LONG x; LONG y; } POINT, *PPOINT, *LPPOINT, POINTL, *PPOINTL;
typedef struct tagPOINTS { SHORT x; SHORT y; } POINTS, *PPOINTS;
typedef struct tagSIZE { LONG cx; LONG cy; } SIZE, *PSIZE, *LPSIZE, SIZEL, *PSIZEL;

typedef struct _SYSTEMTIME {
    WORD wYear; WORD wMonth; WORD wDayOfWeek; WORD wDay;
    WORD wHour; WORD wMinute; WORD wSecond; WORD wMilliseconds;
} SYSTEMTIME, *PSYSTEMTIME, *LPSYSTEMTIME;

typedef struct _FILETIME { DWORD dwLowDateTime; DWORD dwHighDateTime; }
    FILETIME, *PFILETIME, *LPFILETIME;

typedef union _LARGE_INTEGER {
    struct { DWORD LowPart; LONG HighPart; };
    LONGLONG QuadPart;
} LARGE_INTEGER, *PLARGE_INTEGER;

typedef union _ULARGE_INTEGER {
    struct { DWORD LowPart; DWORD HighPart; };
    ULONGLONG QuadPart;
} ULARGE_INTEGER, *PULARGE_INTEGER;

typedef struct _LUID { DWORD LowPart; LONG HighPart; } LUID, *PLUID;

typedef struct _SECURITY_ATTRIBUTES {
    DWORD nLength;
    LPVOID lpSecurityDescriptor;
    BOOL bInheritHandle;
} SECURITY_ATTRIBUTES, *PSECURITY_ATTRIBUTES, *LPSECURITY_ATTRIBUTES;

typedef struct _OVERLAPPED {
    ULONG_PTR Internal;
    ULONG_PTR InternalHigh;
    union {
        struct { DWORD Offset; DWORD OffsetHigh; };
        PVOID Pointer;
    };
    HANDLE hEvent;
} OVERLAPPED, *LPOVERLAPPED;

typedef struct _UNICODE_STRING {
    USHORT Length;
    USHORT MaximumLength;
    PWSTR Buffer;
} UNICODE_STRING, *PUNICODE_STRING;
typedef const UNICODE_STRING *PCUNICODE_STRING;

typedef struct _STRING { USHORT Length; USHORT MaximumLength; PCHAR Buffer; }
    STRING, ANSI_STRING, *PSTRING, *PANSI_STRING;

typedef struct tagMSG {
    HWND hwnd; UINT message; WPARAM wParam; LPARAM lParam; DWORD time; POINT pt;
} MSG, *PMSG, *LPMSG;

typedef struct _PROCESS_INFORMATION {
    HANDLE hProcess; HANDLE hThread; DWORD dwProcessId; DWORD dwThreadId;
} PROCESS_INFORMATION, *PPROCESS_INFORMATION, *LPPROCESS_INFORMATION;

typedef struct _STARTUPINFOW {
    DWORD cb; LPWSTR lpReserved; LPWSTR lpDesktop; LPWSTR lpTitle;
    DWORD dwX; DWORD dwY; DWORD dwXSize; DWORD dwYSize;
    DWORD dwXCountChars; DWORD dwYCountChars; DWORD dwFillAttribute; DWORD dwFlags;
    WORD wShowWindow; WORD cbReserved2; LPBYTE lpReserved2;
    HANDLE hStdInput; HANDLE hStdOutput; HANDLE hStdError;
} STARTUPINFOW, *LPSTARTUPINFOW;

typedef ULONGLONG DWORDLONG, *PDWORDLONG;

typedef struct _MEMORYSTATUSEX {
    DWORD dwLength; DWORD dwMemoryLoad;
    DWORDLONG ullTotalPhys; DWORDLONG ullAvailPhys;
    DWORDLONG ullTotalPageFile; DWORDLONG ullAvailPageFile;
    DWORDLONG ullTotalVirtual; DWORDLONG ullAvailVirtual;
    DWORDLONG ullAvailExtendedVirtual;
} MEMORYSTATUSEX, *LPMEMORYSTATUSEX;

typedef struct _SYSTEM_INFO {
    union {
        DWORD dwOemId;
        struct { WORD wProcessorArchitecture; WORD wReserved; };
    };
    DWORD dwPageSize;
    LPVOID lpMinimumApplicationAddress;
    LPVOID lpMaximumApplicationAddress;
    DWORD_PTR dwActiveProcessorMask;
    DWORD dwNumberOfProcessors;
    DWORD dwProcessorType;
    DWORD dwAllocationGranularity;
    WORD wProcessorLevel;
    WORD wProcessorRevision;
} SYSTEM_INFO, *LPSYSTEM_INFO;

typedef struct _WIN32_FIND_DATAW {
    DWORD dwFileAttributes;
    FILETIME ftCreationTime; FILETIME ftLastAccessTime; FILETIME ftLastWriteTime;
    DWORD nFileSizeHigh; DWORD nFileSizeLow;
    DWORD dwReserved0; DWORD dwReserved1;
    WCHAR cFileName[MAX_PATH];
    WCHAR cAlternateFileName[14];
} WIN32_FIND_DATAW, *PWIN32_FIND_DATAW, *LPWIN32_FIND_DATAW;

typedef struct _OSVERSIONINFOEXW {
    DWORD dwOSVersionInfoSize; DWORD dwMajorVersion; DWORD dwMinorVersion;
    DWORD dwBuildNumber; DWORD dwPlatformId; WCHAR szCSDVersion[128];
    WORD wServicePackMajor; WORD wServicePackMinor; WORD wSuiteMask;
    BYTE wProductType; BYTE wReserved;
} OSVERSIONINFOEXW, *POSVERSIONINFOEXW, *LPOSVERSIONINFOEXW;

#define INVALID_HANDLE_VALUE ((HANDLE)(LONG_PTR)-1)
