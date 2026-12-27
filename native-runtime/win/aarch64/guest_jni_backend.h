#pragma once

#include <cstdint>
#include <memory>
#include <string>
#include <string_view>

#include "armr_jvm.h"

namespace isomr {

// Typed calls into the Rust desktop JVM. Only tokens cross this boundary.
class GuestJniBackend {
public:
    using Handle = std::uint64_t;
    bool Start(std::string_view path, std::string_view classes,
               std::string* error) {
        return Invoke(ARMR_VM_START, error, nullptr, 0, 0, false, path,
                      classes);
    }
    bool Shutdown(std::string* error) {
        return Invoke(ARMR_VM_SHUTDOWN, error);
    }
    bool AttachCurrentThread(std::string* error) {
        return Invoke(ARMR_VM_ATTACH, error);
    }
    bool DetachCurrentThread(std::string* error) {
        return Invoke(ARMR_VM_DETACH, error);
    }
    std::uint32_t GetVersion() const {
        return static_cast<std::uint32_t>(Query(ARMR_VM_VERSION));
    }
    bool FindClass(std::string_view name, Handle* result, std::string* error) {
        return result &&
               Invoke(ARMR_VM_CLASS, error, result, 0, 0, false, name);
    }
    bool GetMethodId(Handle clazz, std::string_view name,
                     std::string_view signature, bool is_static, Handle* result,
                     std::string* error) {
        return result && Invoke(ARMR_VM_METHOD, error, result, clazz, 0,
                                is_static, name, signature);
    }
    bool CallObjectMethod(Handle receiver, Handle method, bool is_static,
                          Handle* result, std::string* error) {
        return result && Invoke(ARMR_VM_CALL_OBJECT, error, result, receiver,
                                method, is_static);
    }
    bool CallVoidMethod(Handle receiver, Handle method, std::string* error) {
        return Invoke(ARMR_VM_CALL_VOID, error, nullptr, receiver, method);
    }
    bool GetObjectClass(Handle object, Handle* result, std::string* error) {
        return result && Invoke(ARMR_VM_GET_CLASS, error, result, object);
    }
    bool NewGlobalRef(Handle source, Handle* result, std::string* error) {
        return result && Invoke(ARMR_VM_GLOBAL, error, result, source);
    }
    bool DeleteLocalRef(Handle ref, std::string* error) {
        return Invoke(ARMR_VM_DELETE_LOCAL, error, nullptr, ref);
    }
    bool DeleteGlobalRef(Handle ref, std::string* error) {
        return Invoke(ARMR_VM_DELETE_GLOBAL, error, nullptr, ref);
    }
    bool DeleteMethod(Handle method, std::string* error) {
        return Invoke(ARMR_VM_DELETE_METHOD, error, nullptr, method);
    }
    bool IsSameObject(Handle left, Handle right, bool* result,
                      std::string* error) {
        Handle value = 0;
        if (!result || !Invoke(ARMR_VM_SAME, error, &value, left, right))
            return false;
        *result = value != 0;
        return true;
    }
    bool ExceptionCheck(bool* result, std::string* error) {
        Handle value = 0;
        if (!result || !Invoke(ARMR_VM_EXCEPTION, error, &value)) return false;
        *result = value != 0;
        return true;
    }
    bool ExceptionClear(std::string* error) {
        return Invoke(ARMR_VM_CLEAR, error);
    }
    std::size_t reference_count() const { return Query(ARMR_VM_REFERENCES); }
    std::size_t method_count() const { return Query(ARMR_VM_METHODS); }
    std::size_t attached_thread_count() const { return Query(ARMR_VM_THREADS); }

private:
    std::unique_ptr<ArmrJvm, decltype(&armr_jvm_destroy)> vm_{armr_jvm_create(),
                                                              armr_jvm_destroy};
    Handle Query(ArmrJvmOp op) const {
        Handle value = 0;
        Invoke(op, nullptr, &value);
        return value;
    }
    bool Invoke(ArmrJvmOp op, std::string* error, Handle* result = nullptr,
                Handle a = 0, Handle b = 0, bool flag = false,
                std::string_view name = {},
                std::string_view signature = {}) const {
        char message[256]{};
        Handle value = 0;
        if (!vm_ || !armr_jvm_request(vm_.get(),
                                      {static_cast<std::uint32_t>(op),
                                       flag ? 1 : 0,
                                       a,
                                       b,
                                       {name.data(), name.size()},
                                       {signature.data(), signature.size()}},
                                      &value, message, sizeof(message))) {
            if (error) *error = vm_ ? message : "desktop JVM allocation failed";
            return false;
        }
        if (result) *result = value;
        return true;
    }
};

}  // namespace isomr
