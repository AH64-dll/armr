// SPDX-License-Identifier: MIT
#define WIN32_LEAN_AND_MEAN
#ifndef UNICODE
#define UNICODE
#endif
#include <windows.h>
#include <windowsx.h>
#include <stdlib.h>
#include "host.h"
enum { CAP=64 };
struct armr_host_window {HWND hwnd,render;HDC dc;HINSTANCE instance;unsigned head,n;int failed,closing;armr_window_event events[CAP];};
static const WCHAR CLASS_NAME[]=L"ArmrOwnedFixtureWindow_v1";
static void emit(armr_host_window *p,uint32_t k,int32_t x,int32_t y){
    if(!p||p->closing)return;
    if(p->n){unsigned last=(p->head+p->n-1)%CAP;
        if(p->events[last].kind==k && (k==ARMR_WIN_MOVE||k==ARMR_WIN_RESIZE||k==ARMR_WIN_REDRAW)){
            p->events[last]=(armr_window_event){k,x,y};return;}}
    if(p->n==CAP){p->failed=1;return;}
    p->events[(p->head+p->n++)%CAP]=(armr_window_event){k,x,y};
}
static uint32_t android_key(WPARAM key){
    if(key>='A'&&key<='Z')return 29+(uint32_t)(key-'A');
    if(key>='0'&&key<='9')return 7+(uint32_t)(key-'0');
    switch(key){
      case VK_BACK:return 67;case VK_RETURN:return 66;case VK_DELETE:return 112;
      case VK_LEFT:return 21;case VK_RIGHT:return 22;case VK_UP:return 19;case VK_DOWN:return 20;
      case VK_SPACE:return 62;default:return 0;
    }
}
static LRESULT CALLBACK wnd(HWND hwnd,UINT msg,WPARAM wp,LPARAM lp){
    armr_host_window *p=(armr_host_window *)GetWindowLongPtrW(hwnd,GWLP_USERDATA);
    if(msg==WM_NCCREATE){
        p=(armr_host_window *)((CREATESTRUCTW*)lp)->lpCreateParams;
        if(p){SetWindowLongPtrW(hwnd,GWLP_USERDATA,(LONG_PTR)p);p->hwnd=hwnd;}
    }
    // Only the visible top-level window has user data. The hidden ANGLE
    // window remains owned until after EGL shutdown (CS_OWNDC).
    if(!p)return DefWindowProcW(hwnd,msg,wp,lp);
    switch(msg){
    case WM_CLOSE:emit(p,ARMR_WIN_CLOSE,0,0);return 0;
    case WM_SETFOCUS:emit(p,ARMR_WIN_FOCUS,1,0);return 0;
    case WM_KILLFOCUS:if(GetCapture()==hwnd)ReleaseCapture();emit(p,ARMR_WIN_FOCUS,0,0);return 0;
    case WM_CAPTURECHANGED:if((HWND)lp!=hwnd && (GetKeyState(VK_LBUTTON)&0x8000)){
        // Native capture loss while dragging is a gesture cancel, never a tap.
        emit(p,ARMR_WIN_CANCEL,0,0);}return 0;
    case WM_SIZE:{
        int w=(int)LOWORD(lp),h=(int)HIWORD(lp);int shown=wp!=SIZE_MINIMIZED&&w>0&&h>0;
        emit(p,ARMR_WIN_MAPPED,shown,0);
        if(shown){
            if(p->render&&!SetWindowPos(p->render,NULL,0,0,w,h,SWP_NOMOVE|SWP_NOZORDER|SWP_NOACTIVATE))p->failed=1;
            emit(p,ARMR_WIN_RESIZE,w,h);}
        return 0;}
    case WM_GETMINMAXINFO:{MINMAXINFO*mm=(MINMAXINFO*)lp;mm->ptMinTrackSize.x=64;mm->ptMinTrackSize.y=64;
        mm->ptMaxTrackSize.x=4096;mm->ptMaxTrackSize.y=4096;return 0;}
    case WM_PAINT:{PAINTSTRUCT ps;if(BeginPaint(hwnd,&ps)){EndPaint(hwnd,&ps);emit(p,ARMR_WIN_REDRAW,0,0);}return 0;}
    case WM_ERASEBKGND:return 1;
    case WM_LBUTTONDOWN:SetCapture(hwnd);emit(p,ARMR_WIN_DOWN,GET_X_LPARAM(lp),GET_Y_LPARAM(lp));return 0;
    case WM_LBUTTONUP:emit(p,ARMR_WIN_UP,GET_X_LPARAM(lp),GET_Y_LPARAM(lp));if(GetCapture()==hwnd)ReleaseCapture();return 0;
    case WM_MOUSEMOVE:if(wp&MK_LBUTTON)emit(p,ARMR_WIN_MOVE,GET_X_LPARAM(lp),GET_Y_LPARAM(lp));return 0;
    case WM_KEYDOWN:case WM_KEYUP:{
        if(msg==WM_KEYDOWN&&wp==VK_ESCAPE){emit(p,ARMR_WIN_ESCAPE,0,0);return 0;}
        uint32_t key=android_key(wp);
        if(key){emit(p,msg==WM_KEYDOWN?ARMR_WIN_KEY_DOWN:ARMR_WIN_KEY_UP,(int32_t)key,0);return 0;}
        break;
    }
    case WM_NCDESTROY:SetWindowLongPtrW(hwnd,GWLP_USERDATA,0);p->hwnd=NULL;emit(p,ARMR_WIN_LOST,0,0);break;
    }
    return DefWindowProcW(hwnd,msg,wp,lp);
}
void armr_win_close(armr_host_window *p){
    if(!p)return;p->closing=1;
    if(p->dc&&p->render)ReleaseDC(p->render,p->dc);
    if(p->render)DestroyWindow(p->render);if(p->hwnd)DestroyWindow(p->hwnd);
    if(p->instance)UnregisterClassW(CLASS_NAME,p->instance);free(p);
}
armr_host_window *armr_win_open(uint32_t w,uint32_t h,armr_window_handles *out){
    if(!out||!w||!h||w>4096||h>4096)return NULL;*out=(armr_window_handles){0};
    armr_host_window *p=calloc(1,sizeof *p);if(!p)return NULL;
    p->instance=GetModuleHandleW(NULL);if(!p->instance)goto bad;
    WNDCLASSEXW cl={0};cl.cbSize=sizeof cl;cl.style=CS_OWNDC;cl.lpfnWndProc=wnd;
    cl.hInstance=p->instance;cl.hCursor=LoadCursorW(NULL,IDC_ARROW);cl.lpszClassName=CLASS_NAME;
    if(!RegisterClassExW(&cl))goto bad;
    RECT box={0,0,(LONG)w,(LONG)h};if(!AdjustWindowRectEx(&box,WS_OVERLAPPEDWINDOW,FALSE,0))goto bad;
    if(!CreateWindowExW(0,CLASS_NAME,L"ARMR | Owned NativeActivity",WS_OVERLAPPEDWINDOW,
        CW_USEDEFAULT,CW_USEDEFAULT,box.right-box.left,box.bottom-box.top,NULL,NULL,p->instance,p))goto bad;
    // Keep ANGLE's framebuffer on a distinct target so its swap cannot hide
    // the visible top-level GDI fallback on existing Windows drivers.
    p->render=CreateWindowExW(WS_EX_TOOLWINDOW,CLASS_NAME,L"",WS_POPUP,0,0,(int)w,(int)h,NULL,NULL,p->instance,NULL);
    if(!p->render)goto bad;p->dc=GetDC(p->render);if(!p->dc)goto bad;
    ShowWindow(p->hwnd,SW_SHOWNORMAL);UpdateWindow(p->hwnd);
    *out=(armr_window_handles){1,3,(uintptr_t)p->dc,(uintptr_t)p->render,(uintptr_t)p->hwnd,0};
    return p;
bad:armr_win_close(p);return NULL;
}
int armr_win_poll(armr_host_window *p,uint32_t timeout,armr_window_event *out){
    if(!p||!out||timeout>1000||p->failed)return -1;
    if(!p->n){DWORD r=MsgWaitForMultipleObjectsEx(0,NULL,timeout,QS_ALLINPUT,MWMO_INPUTAVAILABLE);
        if(r==WAIT_FAILED)return -1;if(r==WAIT_TIMEOUT)return 0;}
    while(!p->n){
        MSG m;if(!PeekMessageW(&m,NULL,0,0,PM_REMOVE))return 0;
        if(m.message==WM_QUIT){emit(p,ARMR_WIN_CLOSE,0,0);break;}
        TranslateMessage(&m);DispatchMessageW(&m);if(p->failed)return -1;
    }
    *out=p->events[p->head];p->head=(p->head+1)%CAP;--p->n;return 1;
}
