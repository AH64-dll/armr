#pragma once

#include <cstdint>
#include <stdexcept>
#include <string>

// Retain genuine source identities after the caller deletes every URI/MIME
// handle, exercise share/replacement/clear and leave no hidden ref at teardown.
template<class Host>
void CheckIntentDataRegistry(Host& h) {
    using Word=std::uint64_t;
    const auto require=[](bool ok,const char* why){if(!ok)throw std::runtime_error(why);};
    const auto ic=h.Class("android/content/Intent"), uc=h.Class("android/net/Uri");
    const auto uns=h.Class("java/lang/UnsupportedOperationException");
    const auto m=[&](const char* n,const char* sig){return h.Method(ic,n,sig);};
    const auto sd=m("setData","(Landroid/net/Uri;)Landroid/content/Intent;"), st=m("setType","(Ljava/lang/String;)Landroid/content/Intent;");
    const auto both=m("setDataAndType","(Landroid/net/Uri;Ljava/lang/String;)Landroid/content/Intent;");
    const auto normal=m("setDataAndNormalize","(Landroid/net/Uri;)Landroid/content/Intent;");
    const auto gd=m("getData","()Landroid/net/Uri;"), gt=m("getType","()Ljava/lang/String;");
    const auto gs=m("getDataString","()Ljava/lang/String;"), scheme=m("getScheme","()Ljava/lang/String;");
    const auto parse=h.Method(uc,"parse","(Ljava/lang/String;)Landroid/net/Uri;",true);
    const auto a=h.Object("Landroid/content/Intent;"), b=h.Object("Landroid/content/Intent;"), ag=h.Dispatch("new_global_ref",a);
    const auto uri=h.Invoke("static_object",uc,parse,{h.String("content://owned/folder/a")}), mime=h.String("image/png");
    const auto same=[&](Word x, Word y){return x&&y&&h.Dispatch("is_same_object",x,y);};
    const auto chain=[&](Word source,Word result){
        require(result&&source!=result&&same(source,result)&&h.Dispatch("get_object_ref_type",result)==1,"Intent data setter did not return owned local alias");
        h.Dispatch("delete_local_ref",result);
    };
    chain(ag,h.Invoke("object",ag,both,{uri,mime}));
    chain(b,h.Invoke("object",b,sd,{uri}));
    auto d=h.Invoke("object",ag,gd), t=h.Invoke("object",ag,gt);
    require(same(d,uri)&&same(t,mime),"Intent data is a copy rather than source identity");
    for(auto ref:{d,t,uri,mime,a})h.Dispatch("delete_local_ref",ref);
    auto d2=h.Invoke("object",ag,gd), d3=h.Invoke("object",b,gd), t2=h.Invoke("object",ag,gt), t3=h.Invoke("object",ag,gt);
    require(d2!=d3&&t2!=t3&&same(d2,d3)&&same(t2,t3)&&h.TextEquals(h.Invoke("object",ag,gs),"content://owned/folder/a")&&
        h.TextEquals(h.Invoke("object",ag,scheme),"content"),"Intent did not preserve data/type after all caller handles were deleted");
    chain(ag,h.Invoke("object",ag,st,{t2}));
    require(!h.Invoke("object",ag,gd)&&same(t2,h.Invoke("object",ag,gt))&&same(d2,h.Invoke("object",b,gd)),"setType semantics or cross-owner retention");
    chain(ag,h.Invoke("object",ag,sd,{d2}));
    require(!h.Invoke("object",ag,gt)&&same(d2,h.Invoke("object",ag,gd)),"setData failed to clear MIME");
    auto bad=h.Invoke("object",ag,normal,{d2}), pending=h.Dispatch("exception_check"), throwable=h.Dispatch("exception_occurred");
    h.Dispatch("exception_clear");
    require(!bad&&pending&&throwable&&h.Dispatch("is_instance_of",throwable,uns)&&same(d2,h.Invoke("object",ag,gd)),"normalization should explicitly refuse and preserve state");
    chain(ag,h.Invoke("object",ag,sd,{0}));
    require(!h.Invoke("object",ag,gd)&&!h.Invoke("object",ag,gt)&&!h.Invoke("object",ag,gs)&&!h.Invoke("object",ag,scheme),"setData(null) did not clear state");
    h.Dispatch("delete_global_ref",ag);
    require(same(d3,h.Invoke("object",b,gd)),"clearing/deleting first Intent released second owner's source");
    chain(b,h.Invoke("object",b,sd,{0}));
    require(!h.Invoke("object",b,gd),"second owner failed clear");
    h.Dispatch("delete_local_ref",b);
}
// Exercise real registered JNI calls without Android SDK, user data or network.
template<class Host>
void CheckUriRegistry(Host& h) {
    using Word=std::uint64_t;
    const auto require=[](bool ok,const char* why){if(!ok)throw std::runtime_error(why);};
    auto cls=h.Class("android/net/Uri"), npe=h.Class("java/lang/NullPointerException");
    auto parse=h.Method(cls,"parse","(Ljava/lang/String;)Landroid/net/Uri;",true);
    auto from=[&](const char* s){return h.Invoke("static_object",cls,parse,{h.String(s)});};
    auto method=[&](const char* name,const char* sig="()Ljava/lang/String;"){return h.Method(cls,name,sig);};
    auto get=[&](Word obj,const char* name,const char* expected){
        auto value=h.Invoke("object",obj,method(name));return expected?h.TextEquals(value,expected):value==0;
    };
    auto flag=[&](Word obj,const char* name,bool expected){return h.Invoke("boolean",obj,method(name,"()Z"))==static_cast<Word>(expected);};
    constexpr const char* source="https://u%40a@[::1]:8443/a%2Fb/?#";
    auto original=from(source);
    require(original&&get(original,"toString",source),"URI parse discarded source");
    auto global=h.Dispatch("new_global_ref",original);h.Dispatch("delete_local_ref",original);
    require(global&&get(global,"getScheme","https")&&get(global,"getEncodedAuthority","u%40a@[::1]:8443")&&
        get(global,"getUserInfo","u@a")&&get(global,"getHost","[::1]")&&
        h.Invoke("int",global,method("getPort","()I"))==8443&&get(global,"getEncodedPath","/a%2Fb/")&&
        get(global,"getPath","/a/b/")&&get(global,"getLastPathSegment","a/b")&&get(global,"getQuery","")&&
        get(global,"getFragment",""),"URI components or alias lifetime");
    auto opaque=from("mailto:user%2Btag@example.org?subject=x"), rel=from("folder/a#?ignored"), empty=from("file:///a");
    require(opaque&&rel&&empty&&flag(opaque,"isOpaque",true)&&flag(opaque,"isAbsolute",true)&&
        get(opaque,"getPath",nullptr)&&get(opaque,"getAuthority",nullptr)&&get(opaque,"getSchemeSpecificPart","user+tag@example.org?subject=x")&&
        flag(rel,"isRelative",true)&&flag(rel,"isHierarchical",true)&&get(rel,"getScheme",nullptr)&&get(rel,"getQuery",nullptr)&&
        get(rel,"getFragment","?ignored")&&get(empty,"getAuthority",""),"URI opaque/relative or absent/empty semantics");
    auto decoder=h.Method(cls,"decode","(Ljava/lang/String;)Ljava/lang/String;",true);
    require(h.TextEquals(h.Invoke("static_object",cls,decoder,{h.String("%F0%9F%98%80+%00")}),
        "\xed\xa0\xbd\xed\xb8\x80+\xc0\x80"),"URI decoded UTF16");
    auto other=from(source);
    require(other&&!h.Dispatch("is_same_object",global,other)&&
        h.Invoke("boolean",global,method("equals","(Ljava/lang/Object;)Z"),{other})&&
        h.Invoke("int",global,method("hashCode","()I"))==h.Invoke("int",other,method("hashCode","()I")),
        "URI equality must be lexical, not object identity");
    auto bad=h.Invoke("static_object",cls,parse,{0}), pending=h.Dispatch("exception_check"), ex=h.Dispatch("exception_occurred");
    h.Dispatch("exception_clear");
    require(!bad&&pending&&ex&&h.Dispatch("is_instance_of",ex,npe)&&!h.Dispatch("exception_check"),"Uri.parse(null) did not throw");
    h.Dispatch("delete_global_ref",global);
    CheckIntentDataRegistry(h);
}
