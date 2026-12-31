// ARMR-owned Android game code. SQLite itself is the unmodified, public-domain
// release compiled for ARM64, not a host DB API or a scripted receipt.
#include "sqlite3.h"
#include <cstdio>
#include <cstring>
#include <unistd.h>
static bool sqlite_level(android_app* app,bool& flipped) {
    const char* base=app->activity->internalDataPath;
    char path[1024];if(!base||std::snprintf(path,sizeof(path),"%s/tiles.sqlite3",base)>=(int)sizeof(path)) return false;
    __android_log_print(ANDROID_LOG_INFO,"SQLLEVEL","begin sqlite=%s",sqlite3_libversion());
    sqlite3* db=nullptr;sqlite3* other=nullptr;sqlite3_stmt* st=nullptr;
    int rc=sqlite3_open_v2(path,&db,SQLITE_OPEN_READWRITE|SQLITE_OPEN_CREATE|SQLITE_OPEN_FULLMUTEX,nullptr);
    auto err=[&](const char* stage){__android_log_print(ANDROID_LOG_ERROR,"SQLLEVEL","stage=%s sqlite=%d extended=%d message=%s",stage,rc,db?sqlite3_extended_errcode(db):-1,db?sqlite3_errmsg(db):"no db");if(st)sqlite3_finalize(st);if(other)sqlite3_close(other);if(db)sqlite3_close(db);return false;};
    auto exec=[&](const char* sql)->bool {rc=sqlite3_exec(db,sql,nullptr,nullptr,nullptr);return rc==SQLITE_OK;};
    auto query=[&](const char* sql,int& out)->bool {
        rc=sqlite3_prepare_v2(db,sql,-1,&st,nullptr);if(rc!=SQLITE_OK)return false;
        rc=sqlite3_step(st);if(rc!=SQLITE_ROW)return false;out=sqlite3_column_int(st,0);
        rc=sqlite3_finalize(st);st=nullptr;return rc==SQLITE_OK;
    };
    if(rc!=SQLITE_OK)return err("open");
    if(!exec("PRAGMA synchronous=FULL; CREATE TABLE IF NOT EXISTS progress(slot INTEGER PRIMARY KEY, visits INTEGER NOT NULL, label TEXT NOT NULL, mark BLOB NOT NULL); BEGIN IMMEDIATE; INSERT OR IGNORE INTO progress VALUES(1,0,'',x'');")){
        if(rc!=SQLITE_BUSY)return err("begin");
        // A different process owns the writer lock. Display the paused board, do
        // not decrement/increment the persisted visit, and allow a later retry.
        sqlite3_close(db); db=nullptr; flipped=false;
        __android_log_print(ANDROID_LOG_INFO,"SQLLEVEL","write-busy paused=1 save-unchanged=1");
        return true;
    }
    int previous=-1;if(!query("SELECT visits FROM progress WHERE slot=1",previous)||previous<0||previous>1000000)return err("read");
    // The optional marker is in this app's save directory. Exercise genuine hot-journal
    // recovery: commit the journal to disk but do not commit or close the DB.
    char interrupt[1100];
    std::snprintf(interrupt,sizeof(interrupt),"%s/interrupt-next",base);
    if (auto* marker=std::fopen(interrupt,"rb")){
        std::fclose(marker);
        if(std::remove(interrupt)!=0 || !exec("UPDATE progress SET label='ARMR_UNCOMMITTED_PARTIAL',visits=-70 WHERE slot=1;")) return err("interrupt-update");
        rc=sqlite3_db_cacheflush(db);if(rc!=SQLITE_OK)return err("interrupt-flush");
        __android_log_print(ANDROID_LOG_INFO,"SQLLEVEL","dirty-pages-flushed previous=%d guest-exiting-before-commit=1",previous);
        _exit(0);
    }
    char prefs[1024];
    if(std::snprintf(prefs,sizeof(prefs),"%s/settings.sqlite3",base)>=(int)sizeof(prefs))return err("settings-path");
    rc=sqlite3_open_v2(prefs,&other,SQLITE_OPEN_READWRITE|SQLITE_OPEN_CREATE,nullptr);
    if(rc!=SQLITE_OK)return err("settings-open");
    rc=sqlite3_exec(other,"BEGIN IMMEDIATE; CREATE TABLE IF NOT EXISTS config(k INTEGER PRIMARY KEY, v TEXT); INSERT OR REPLACE INTO config VALUES(1,'lunar'); COMMIT;",nullptr,nullptr,nullptr);
    if(rc!=SQLITE_OK)return err("independent-writer");
    rc=sqlite3_close(other);other=nullptr;if(rc!=SQLITE_OK)return err("settings-close");
    rc=sqlite3_open_v2(path,&other,SQLITE_OPEN_READWRITE|SQLITE_OPEN_FULLMUTEX,nullptr);if(rc!=SQLITE_OK)return err("second-open");
    int busy=sqlite3_exec(other,"BEGIN IMMEDIATE",nullptr,nullptr,nullptr);
    if(busy!=SQLITE_BUSY) return err("second-writer-not-busy");
    rc=sqlite3_close(other);other=nullptr;if(rc!=SQLITE_OK)return err("second-close");
    rc=sqlite3_prepare_v2(db,"UPDATE progress SET visits=?,label=?,mark=? WHERE slot=1",-1,&st,nullptr);if(rc!=SQLITE_OK)return err("prepare");
    static const unsigned char mark[]={0x53,0,0x71,0xff,0x21};
    const char label[]="مرفأ القمر";
    if(sqlite3_bind_int(st,1,previous+1)!=SQLITE_OK||sqlite3_bind_text(st,2,label,-1,SQLITE_TRANSIENT)!=SQLITE_OK||
       sqlite3_bind_blob(st,3,mark,sizeof(mark),SQLITE_TRANSIENT)!=SQLITE_OK)return err("bind");
    rc=sqlite3_step(st);if(rc!=SQLITE_DONE)return err("update");
    rc=sqlite3_finalize(st);st=nullptr;if(rc!=SQLITE_OK||!exec("COMMIT; BEGIN IMMEDIATE; UPDATE progress SET visits=-100; ROLLBACK;"))return err("commit-rollback");
    int current=0;if(!query("SELECT visits FROM progress WHERE slot=1",current)||current!=previous+1)return err("rolled-back-value");
    sqlite3_int64 changes=sqlite3_total_changes64(db);
    rc=sqlite3_close(db);db=nullptr;if(rc!=SQLITE_OK)return false;
    flipped=(current&1)!=0;
    __android_log_print(ANDROID_LOG_INFO,"SQLLEVEL","previous=%d saved=%d contention=%d independent-writer=1 rolled_back=1 palette=%d changes=%lld",previous,current,busy,flipped,(long long)changes);
    return true;
}
