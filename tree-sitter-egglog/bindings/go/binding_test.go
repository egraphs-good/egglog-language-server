package tree_sitter_egglog_test

import (
	"testing"

	tree_sitter "github.com/tree-sitter/go-tree-sitter"
	tree_sitter_egglog "github.com/egraphs-good/egglog-language-server/bindings/go"
)

func TestCanLoadGrammar(t *testing.T) {
	language := tree_sitter.NewLanguage(tree_sitter_egglog.Language())
	if language == nil {
		t.Errorf("Error loading Egglog grammar")
	}
}
