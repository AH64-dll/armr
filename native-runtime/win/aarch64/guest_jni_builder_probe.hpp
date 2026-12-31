#pragma once

#include <cstdint>
#include <stdexcept>
#include <string>

// Same production registry driver as the other native framework smoke checks.
template <class Host>
void CheckBuilderRegistry(Host& h) {
    using Word = std::uint64_t;
    const auto require = [](bool ok, const char* why) {
        if (!ok) throw std::runtime_error(why);
    };
    for (const char* type : {"java/lang/StringBuilder","java/lang/StringBuffer"}) {
        const std::string desc = std::string("L") + type + ";";
        const auto cls = h.Class(type);
        const auto original = h.Object(desc);
        const auto global = h.Dispatch("new_global_ref",original);
        const auto unknown = h.Object("Ljava/lang/Object;");
        const auto unsupported = h.Class("java/lang/UnsupportedOperationException");
        const auto append = [&](const char* args) {
            return h.Method(cls,"append",(std::string(args)+desc).c_str());
        };
        const auto as_string = h.Method(cls,"toString","()Ljava/lang/String;");
        const auto chain = [&](Word source, Word method, Word value) {
            const auto result = h.Invoke("object",source,method,{value});
            require(result && result != source && h.Dispatch("is_same_object",source,result) &&
                       h.Dispatch("get_object_ref_type",result)==1, "builder returned input instead of a new local alias");
            h.Dispatch("delete_local_ref",result);
            require(h.Dispatch("get_object_ref_type",source)!=0,"deleting a builder return killed the source");
        };
        chain(original,append("(I)"),static_cast<Word>(-7));
        chain(global,append("(Ljava/lang/String;)"),0);
        chain(original,append("(C)"),0x20ac);
        chain(original,append("(C)"),0);
        chain(global,append("(Ljava/lang/CharSequence;)"),original);
        const auto raised = [&](Word method, Word argument) {
            auto result=h.Invoke("object",original,method,{argument});
            auto pending=h.Dispatch("exception_check"), ex=h.Dispatch("exception_occurred");
            h.Dispatch("exception_clear");
            require(!result && pending && ex && h.Dispatch("is_instance_of",ex,unsupported),
                    "unsupported builder value or overload silently fabricated content");
            h.Dispatch("delete_local_ref",ex);
        };
        raised(append("(Ljava/lang/Object;)"),unknown);
        raised(append("(D)"),0); // unsupported; Rust must not decode a general register as double.
        const auto value=h.Invoke("object",global,as_string);
        const std::string unit="-7null\xe2\x82\xac\xc0\x80";
        require(h.TextEquals(value,unit+unit),"builder aliases lost UTF16 data or mutated on refusal");
        h.Dispatch("delete_global_ref",global);
        h.Dispatch("delete_local_ref",original);
    }
}
