#define NOMINMAX
#include <windows.h>

#include <filesystem>
#include <fstream>
#include <iostream>
#include <stdexcept>
#include <string_view>
#include <unordered_map>

namespace fs = std::filesystem;

std::string_view trim(std::string_view value) {
    constexpr auto whitespace = " \r\n\t\f\v";
    const auto first = value.find_first_not_of(whitespace);
    if (first == std::string_view::npos) return {};
    return value.substr(first, value.find_last_not_of(whitespace) - first + 1);
}

fs::path normalize(const fs::path& path) {
    auto result = path.lexically_normal().make_preferred();
    if (result != result.root_path() && result.filename().empty()) {
        result = result.parent_path();
    }
    return result;
}

std::wstring key(const fs::path& path) {
    auto value = path.native();
    if (!value.empty()) CharLowerBuffW(value.data(), static_cast<DWORD>(value.size()));
    return value;
}

fs::path resolve(const fs::path& cwd, const fs::path& map_file) {
    std::ifstream file(map_file, std::ios::binary);
    if (!file) throw std::runtime_error("cannot open map");

    std::unordered_map<std::wstring, fs::path> mappings;
    bool first_line = true;
    for (std::string raw; std::getline(file, raw);) {
        std::string_view line(raw);
        if (first_line && line.starts_with("\xef\xbb\xbf")) line.remove_prefix(3);
        first_line = false;
        line = trim(line);
        if (line.empty() || line.starts_with('#')) continue;
        const auto separator = line.find('|');
        if (separator == std::string_view::npos) throw std::runtime_error("invalid map entry");
        const auto project_text = trim(line.substr(0, separator));
        const auto jdk_text = trim(line.substr(separator + 1));
        const auto utf8_path = [](std::string_view value) {
            return fs::path(std::u8string(value.begin(), value.end()));
        };
        const auto jdk = utf8_path(jdk_text);
        if (project_text.empty() || !jdk.is_absolute() || jdk_text.contains('|')) {
            throw std::runtime_error("invalid map entry");
        }
        const auto project = normalize(map_file.parent_path() / utf8_path(project_text));
        mappings.insert_or_assign(key(project), normalize(jdk));
    }
    if (file.bad()) throw std::runtime_error("cannot read map");

    for (auto dir = normalize(cwd);;) {
        if (const auto found = mappings.find(key(dir)); found != mappings.end()) return found->second;
        const auto parent = dir.parent_path();
        if (dir == parent) return {};
        dir = parent;
    }
}

std::string json_string(const fs::path& path) {
    constexpr auto hex = "0123456789abcdef";
    std::string json = "\"";
    for (const auto ch : path.u8string()) {
        if (ch == '"' || ch == '\\') {
            json += '\\';
            json += static_cast<char>(ch);
        } else if (ch <= 0x1f || ch == 0x7f) {
            json += "\\u00";
            json += hex[ch >> 4];
            json += hex[ch & 0xf];
        } else {
            json += static_cast<char>(ch);
        }
    }
    return json + '"';
}

int wmain(int argc, wchar_t** argv) {
    try {
        if (argc == 2 && std::wstring_view(argv[1]) == L"noop") {
            std::cout << "null\n";
            return 0;
        }
        if (argc != 6 || std::wstring_view(argv[1]) != L"env" ||
            std::wstring_view(argv[2]) != L"--cwd" || std::wstring_view(argv[4]) != L"--map" ||
            !fs::path(argv[3]).is_absolute() || !fs::path(argv[5]).is_absolute()) {
            throw std::runtime_error("usage: cart env --cwd <absolute path> --map <absolute path>");
        }
        const auto jdk = resolve(argv[3], normalize(argv[5]));
        std::cout << (jdk.empty() ? "null" : json_string(jdk)) << '\n';
        return 0;
    } catch (const std::exception& error) {
        std::cerr << error.what() << '\n';
        return 1;
    }
}
