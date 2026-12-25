// SPDX-License-Identifier: MIT
// Small owner-thread Xlib ABI bridge; all activity/presentation logic stays in Rust.
#include "host.h"
#include "../armr_egl_session.h"
#include <X11/Xlib.h>
#include <X11/Xutil.h>
#include <X11/keysym.h>
#include <X11/XKBlib.h>
#include <EGL/egl.h>
#include <errno.h>
#include <poll.h>
#include <stdlib.h>
struct armr_host_window{Display *d;Window w; Colormap cm;Atom protocols,close;};
void armr_win_close(armr_host_window *p){
    if(!p)return;
    if(p->d){if(p->w)XDestroyWindow(p->d,p->w);if(p->cm)XFreeColormap(p->d,p->cm);XCloseDisplay(p->d);}
    free(p);
}
armr_host_window *armr_win_open(uint32_t w,uint32_t h,armr_window_handles *out){
    if(!out||!w||!h||w>4096||h>4096)return NULL;
    *out=(armr_window_handles){0};
    armr_host_window *p=calloc(1,sizeof *p);if(!p)return NULL;
    p->d=XOpenDisplay(NULL);if(!p->d)goto bad;
    // Select the actual matching native visual; an RGB default root visual
    // is often incompatible with RGBA8. This dedicated X11 connection/display
    // has no other EGL owner. Re-initialization by GuestEgl follows create.
    const armr_egl_session_api_v1 *api=armr_egl_get_session_api_v1();
    const armr_egl_query_api_v1 *query=armr_egl_get_query_api_v1();
    uintptr_t d=api->display(ARMR_X11,(uintptr_t)p->d);
    if(!d||!api->initialize(d))goto bad;
    uintptr_t c=api->config(d,0,0); int32_t visual=0;
    int found=c&&query->attribute(d,c,EGL_NATIVE_VISUAL_ID,&visual)&&visual>0;
    if(!api->terminate(d)||!found)goto bad;
    XVisualInfo mask={0};mask.visualid=(VisualID)(uint32_t)visual;int n=0;
    XVisualInfo *vis=XGetVisualInfo(p->d,VisualIDMask,&mask,&n);
    if(!vis||n<1){if(vis)XFree(vis);goto bad;}
    Window root=RootWindow(p->d,vis[0].screen);
    p->cm=XCreateColormap(p->d,root,vis[0].visual,AllocNone);
    XSetWindowAttributes a={0};a.colormap=p->cm;a.border_pixel=0;
    Bool detectable=False;(void)XkbSetDetectableAutoRepeat(p->d,True,&detectable);
    a.event_mask=StructureNotifyMask|FocusChangeMask|ExposureMask|ButtonPressMask|ButtonReleaseMask|ButtonMotionMask|KeyPressMask|KeyReleaseMask;
    p->w=XCreateWindow(p->d,root,0,0,w,h,0,vis[0].depth,InputOutput,vis[0].visual,CWColormap|CWBorderPixel|CWEventMask,&a);
    XFree(vis);if(!p->w)goto bad;
    p->protocols=XInternAtom(p->d,"WM_PROTOCOLS",False);p->close=XInternAtom(p->d,"WM_DELETE_WINDOW",False);
    if(!p->protocols||!p->close||!XSetWMProtocols(p->d,p->w,&p->close,1))goto bad;
    XSizeHints hints={0};hints.flags=PMinSize|PMaxSize;hints.min_width=2;hints.min_height=2;
    hints.max_width=4096;hints.max_height=4096;XSetWMNormalHints(p->d,p->w,&hints);
    XStoreName(p->d,p->w,"ARMR | Owned NativeActivity");XMapWindow(p->d,p->w);XFlush(p->d);
    *out=(armr_window_handles){1,ARMR_X11,(uintptr_t)p->d,p->w,p->w,(uint32_t)visual};return p;
bad:armr_win_close(p);return NULL;
}
static uint32_t android_key(KeySym key){
    if(key>=XK_a&&key<=XK_z)return 29+(uint32_t)(key-XK_a);
    if(key>=XK_A&&key<=XK_Z)return 29+(uint32_t)(key-XK_A);
    if(key>=XK_0&&key<=XK_9)return 7+(uint32_t)(key-XK_0);
    switch(key){
     case XK_BackSpace:return 67;case XK_Return:return 66;case XK_Delete:return 112;
     case XK_Left:return 21;case XK_Right:return 22;case XK_Up:return 19;case XK_Down:return 20;
     case XK_space:return 62;default:return 0;}
}
int armr_win_poll(armr_host_window *p,uint32_t timeout,armr_window_event *out){
    if(!p||!out||timeout>1000)return -1;
    if(!XPending(p->d)){
        struct pollfd fd={ConnectionNumber(p->d),POLLIN,0};
        int n=poll(&fd,1,(int)timeout);if(n<0)return errno==EINTR?0:-1;
        if(n==0)return 0;
        if(fd.revents&(POLLERR|POLLHUP|POLLNVAL))return -1;
        if(!XPending(p->d))return 0;
    }
    XEvent e;XNextEvent(p->d,&e);if(e.xany.window!=p->w)return 0;
    *out=(armr_window_event){0};switch(e.type){
    case ClientMessage:if(e.xclient.message_type!=p->protocols||e.xclient.format!=32||(Atom)e.xclient.data.l[0]!=p->close)return 0;out->kind=ARMR_WIN_CLOSE;break;
    case DestroyNotify:p->w=0;out->kind=ARMR_WIN_LOST;break;
    case MapNotify:case UnmapNotify:out->kind=ARMR_WIN_MAPPED;out->x=e.type==MapNotify;break;
    case ConfigureNotify:out->kind=ARMR_WIN_RESIZE;out->x=e.xconfigure.width;out->y=e.xconfigure.height;break;
    case Expose:if(e.xexpose.count)return 0;out->kind=ARMR_WIN_REDRAW;break;
    case FocusIn:case FocusOut:out->kind=ARMR_WIN_FOCUS;out->x=e.type==FocusIn;break;
    case ButtonPress:case ButtonRelease:if(e.xbutton.button!=Button1)return 0;out->kind=e.type==ButtonPress?ARMR_WIN_DOWN:ARMR_WIN_UP;out->x=e.xbutton.x;out->y=e.xbutton.y;break;
    case MotionNotify:out->kind=ARMR_WIN_MOVE;out->x=e.xmotion.x;out->y=e.xmotion.y;break;
    case KeyPress:case KeyRelease:{
        KeySym sym=XLookupKeysym(&e.xkey,0);
        if(e.type==KeyPress&&sym==XK_Escape){out->kind=ARMR_WIN_ESCAPE;break;}
        uint32_t key=android_key(sym);if(!key)return 0;
        // Servers without detectable autorepeat send adjacent release/press
        // pairs with the same keycode and timestamp; skip only that release.
        if(e.type==KeyRelease&&XEventsQueued(p->d,QueuedAlready)>0){
            XEvent next;XPeekEvent(p->d,&next);
            if(next.type==KeyPress&&next.xkey.window==e.xkey.window&&next.xkey.keycode==e.xkey.keycode&&next.xkey.time==e.xkey.time)return 0;
        }
        out->kind=e.type==KeyPress?ARMR_WIN_KEY_DOWN:ARMR_WIN_KEY_UP;out->x=(int32_t)key;break;
    }
    default:return 0;}
    return 1;
}
