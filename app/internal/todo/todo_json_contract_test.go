package todo

import (
	"encoding/json"
	"strings"
	"testing"
)

func TestTodoTaskClosedJSONBoundariesAndZeroOmission(t *testing.T) {
	task := todoTask{
		ID:         "task-1",
		Title:      "Milk",
		Status:     "notStarted",
		Importance: "normal",
		DueDateTime: &todoDateTimeTimeZone{
			DateTime: "2026-07-12T00:00:00.0000000",
			TimeZone: "America/Chicago",
		},
		Body: &todoItemBody{
			Content:     "Two percent",
			ContentType: "text",
		},
	}

	encoded, err := json.Marshal(task)
	if err != nil {
		t.Fatal(err)
	}
	got := string(encoded)
	want := `{"id":"task-1","title":"Milk","status":"notStarted","importance":"normal","dueDateTime":{"dateTime":"2026-07-12T00:00:00.0000000","timeZone":"America/Chicago"},"body":{"content":"Two percent","contentType":"text"}}`
	if got != want {
		t.Fatalf("todo task JSON changed:\n got: %s\nwant: %s", got, want)
	}
	for _, privateZero := range []string{`"_etag"`} {
		if strings.Contains(got, privateZero) {
			t.Fatalf("zero private field %s was not omitted: %s", privateZero, got)
		}
	}
}
