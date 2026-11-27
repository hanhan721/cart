package main

import (
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"strings"
)

func resolve(cwd, mapFile string) (any, error) {
	data, err := os.ReadFile(mapFile)
	if err != nil {
		return nil, err
	}
	mappings := make(map[string]string)
	for _, line := range strings.Split(strings.TrimPrefix(string(data), "\uFEFF"), "\n") {
		line = strings.TrimSpace(line)
		if line == "" || strings.HasPrefix(line, "#") {
			continue
		}
		project, jdk, found := strings.Cut(line, "|")
		project, jdk = strings.TrimSpace(project), strings.TrimSpace(jdk)
		if !found || project == "" || !filepath.IsAbs(jdk) || strings.Contains(jdk, "|") {
			return nil, fmt.Errorf("invalid map entry")
		}
		if !filepath.IsAbs(project) {
			project = filepath.Join(filepath.Dir(mapFile), project)
		}
		mappings[strings.ToLower(filepath.Clean(project))] = filepath.Clean(jdk)
	}
	for dir := filepath.Clean(cwd); ; dir = filepath.Dir(dir) {
		if jdk, found := mappings[strings.ToLower(dir)]; found {
			return jdk, nil
		}
		if filepath.Dir(dir) == dir {
			return nil, nil
		}
	}
}

func run(args []string) error {
	if len(args) == 1 && args[0] == "noop" {
		_, err := fmt.Fprintln(os.Stdout, "null")
		return err
	}
	if len(args) != 5 || args[0] != "env" || args[1] != "--cwd" || args[3] != "--map" ||
		!filepath.IsAbs(args[2]) || !filepath.IsAbs(args[4]) {
		return fmt.Errorf("usage: cart env --cwd <absolute path> --map <absolute path>")
	}
	jdk, err := resolve(args[2], filepath.Clean(args[4]))
	if err != nil {
		return err
	}
	encoder := json.NewEncoder(os.Stdout)
	encoder.SetEscapeHTML(false)
	return encoder.Encode(jdk)
}

func main() {
	if err := run(os.Args[1:]); err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
}
